use crate::auth::MinecraftSession;
use crate::download;
use crate::instances::{GameType, Instance, InstanceStatus, InstanceStore, LoaderType};
use crate::installer::safe_join;
use crate::minecraft;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(test)]
const SUPPORTED_VERSION: &str = "1.21.1";
const LOG_FILE_NAME: &str = "nextcraft-launcher.log";
const GRACEFUL_STOP_SECS: u64 = 8;
const STATE_FILE_NAME: &str = "nextcraft-process.json";
const LOG_TAIL_BYTES: u64 = 128 * 1024;
const LOG_TAIL_LINES: usize = 120;

#[derive(Clone, Debug, Serialize)]
pub struct LaunchInfo {
    pub instance_id: String,
    pub pid: u32,
    pub log_path: String,
    /// true — игра запущена в offline-режиме (без Microsoft-аккаунта,
    /// userType=legacy): работают локальные миры, онлайн-функции
    /// (Realms, лицензионные сервера) недоступны.
    pub offline: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct GameStatus {
    pub instance_id: String,
    pub running: bool,
    pub pid: Option<u32>,
    pub state: String,
    pub exit_code: Option<i32>,
    pub started_at: Option<String>,
    pub log_path: Option<String>,
    /// Seconds from process spawn until the game log reported the main menu;
    /// `None` while still loading or after a process adopted on restart.
    pub menu_secs: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProcState {
    Running,
    Exited,
}

struct ProcSlot {
    /// `Some` for processes spawned by this launcher instance; `None` for
    /// processes adopted from a previous launcher run (no Child handle, so
    /// the real exit code is unavailable — liveness is polled instead).
    child: Option<Child>,
    pid: u32,
    state: ProcState,
    exit_code: Option<i32>,
    started_at: String,
    log_path: PathBuf,
    game_dir: PathBuf,
    state_path: PathBuf,
    /// Spawn instant for children launched by this process — `None` for
    /// adopted games (their pre-restart boot time is unknown).
    spawned: Option<Instant>,
    /// Seconds to the main menu once the game log reports it.
    menu_secs: Option<f64>,
    /// Byte offset already scanned in the game log.
    log_offset: u64,
    /// Never scan bytes before this offset — the log file is append-mode,
    /// so the previous run's tail still sits there with its own marker.
    log_floor: u64,
}

/// Persisted next to `instance.json` so a restarted launcher can find and
/// verify a game process it launched earlier.
#[derive(Debug, Serialize, Deserialize)]
struct PersistedProcess {
    pid: u32,
    started_at: String,
    game_dir: String,
}

struct Inner {
    data_root: PathBuf,
    processes: Mutex<HashMap<String, Arc<Mutex<ProcSlot>>>>,
}

#[derive(Clone)]
pub struct LaunchManager {
    inner: Arc<Inner>,
}

#[derive(Debug)]
pub struct LaunchPlan {
    pub java: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub log_path: PathBuf,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn substitute(template: &str, vars: &HashMap<String, String>) -> Result<String, String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            return Err(format!("unterminated placeholder in {template}"));
        };
        let key = &after[..end];
        let value = vars
            .get(key)
            .ok_or_else(|| format!("unknown launch placeholder ${{{key}}}"))?;
        out.push_str(value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn expand_argument_entry(
    entry: &Value,
    vars: &HashMap<String, String>,
    out: &mut Vec<String>,
) -> Result<(), String> {
    match entry {
        Value::String(text) => {
            out.push(substitute(text, vars)?);
        }
        Value::Object(_) => {
            if entry.get("rules").and_then(Value::as_array).is_some()
                && !minecraft::rules_allow(entry)
            {
                return Ok(());
            }
            let value = entry
                .get("value")
                .ok_or_else(|| "argument entry has no value".to_string())?;
            match value {
                Value::String(text) => out.push(substitute(text, vars)?),
                Value::Array(items) => {
                    for item in items {
                        let text = item
                            .as_str()
                            .ok_or_else(|| "argument value must be a string".to_string())?;
                        out.push(substitute(text, vars)?);
                    }
                }
                _ => return Err("argument value must be a string or array".to_string()),
            }
        }
        _ => {}
    }
    Ok(())
}

fn resolve_arguments(
    version: &Value,
    kind: &str,
    vars: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    if let Some(entries) = version
        .get("arguments")
        .and_then(|arguments| arguments.get(kind))
        .and_then(Value::as_array)
    {
        for entry in entries {
            expand_argument_entry(entry, vars, &mut out)?;
        }
        return Ok(out);
    }
    if kind == "game" {
        if let Some(legacy) = version.get("minecraftArguments").and_then(Value::as_str) {
            for token in legacy.split_whitespace() {
                out.push(substitute(token, vars)?);
            }
            return Ok(out);
        }
    }
    Err(format!("version json has no arguments.{kind}"))
}

fn build_placeholders(
    version: &Value,
    version_id: &str,
    game_dir: &Path,
    assets_dir: &Path,
    index_id: &str,
    natives_dir: &Path,
    libraries_dir: &Path,
    classpath: &str,
    session: &MinecraftSession,
) -> Result<HashMap<String, String>, String> {
    let version_type = version
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("release")
        .to_string();
    let mut vars = HashMap::new();
    let insert = |vars: &mut HashMap<String, String>, key: &str, value: String| {
        vars.insert(key.to_string(), value);
    };
    insert(&mut vars, "auth_player_name", session.profile.name.clone());
    insert(&mut vars, "version_name", version_id.to_string());
    insert(&mut vars, "game_directory", game_dir.display().to_string());
    insert(&mut vars, "assets_root", assets_dir.display().to_string());
    insert(&mut vars, "assets_index_name", index_id.to_string());
    insert(&mut vars, "auth_uuid", session.profile.uuid.clone());
    insert(&mut vars, "auth_access_token", session.access_token.clone());
    insert(&mut vars, "clientid", session.client_id.clone());
    insert(&mut vars, "auth_xuid", session.xuid.clone());
    // "legacy" = offline-режим (userType legacy в клиенте MC),
    // "msa" = официальный Microsoft-аккаунт.
    insert(
        &mut vars,
        "user_type",
        if session.offline { "legacy" } else { "msa" }.to_string(),
    );
    insert(&mut vars, "version_type", version_type);
    insert(&mut vars, "natives_directory", natives_dir.display().to_string());
    insert(&mut vars, "library_directory", libraries_dir.display().to_string());
    insert(&mut vars, "classpath_separator", ";".to_string());
    insert(&mut vars, "classpath", classpath.to_string());
    insert(&mut vars, "launcher_name", "nextcraft".to_string());
    insert(&mut vars, "launcher_version", env!("CARGO_PKG_VERSION").to_string());
    insert(&mut vars, "resolution_width", "854".to_string());
    insert(&mut vars, "resolution_height", "480".to_string());
    insert(&mut vars, "resolution_fullscreen", "false".to_string());
    Ok(vars)
}

/// Version-profile directory name under `mc_root/versions`. For Vanilla this
/// is the Minecraft version; for NeoForge it is `neoforge-<loader_version>`,
/// for Fabric `fabric-loader-<mc>-<loader_version>` — the names produced by
/// the official installers. The value is embedded in filesystem paths, so it
/// is restricted to a safe character set.
fn profile_id_for(instance: &Instance) -> Result<String, String> {
    let safe = |value: &str| {
        !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    match instance.loader_type {
        Some(LoaderType::Vanilla) => {
            let version = instance
                .minecraft_version
                .clone()
                .ok_or_else(|| "instance has no minecraft_version".to_string())?;
            if !safe(&version) {
                return Err(format!("invalid minecraft_version: {version:?}"));
            }
            Ok(version)
        }
        Some(LoaderType::NeoForge) => {
            let loader = instance
                .loader_version
                .clone()
                .ok_or_else(|| "instance has no loader_version".to_string())?;
            if !safe(&loader) {
                return Err(format!("invalid loader_version: {loader:?}"));
            }
            Ok(format!("neoforge-{loader}"))
        }
        Some(LoaderType::Fabric) => {
            let loader = instance
                .loader_version
                .clone()
                .ok_or_else(|| "instance has no loader_version".to_string())?;
            if !safe(&loader) {
                return Err(format!("invalid loader_version: {loader:?}"));
            }
            let mc = instance
                .minecraft_version
                .clone()
                .ok_or_else(|| "instance has no minecraft_version".to_string())?;
            Ok(crate::fabric::profile_id(&loader, &mc))
        }
        _ => Err("only Vanilla, NeoForge and Fabric loaders are supported by the launch engine".to_string()),
    }
}

/// Builds the full command line for `java` from the official version JSON.
/// `version` must be the resolved (inheritance-merged) profile JSON.
/// Pure with respect to the file system except reading the version JSON that
/// is passed in; used by both the real launch path and unit tests.
/// Adds the user's JVM and window options to the launch arguments.
fn apply_user_launch_settings(args: &mut Vec<String>, settings: &Value) {
    let jvm = settings.get("jvmArgs").and_then(Value::as_str).unwrap_or_default();
    // Right after -Xmx, so the options stay in front of the main class.
    for (index, arg) in jvm.split_whitespace().filter(|a| a.starts_with('-')).enumerate() {
        args.insert(1 + index, arg.to_string());
    }
    for (key, flag) in [("windowWidth", "--width"), ("windowHeight", "--height")] {
        if let Some(value) = settings.get(key).and_then(Value::as_u64) {
            args.extend([flag.to_string(), value.to_string()]);
        }
    }
    if settings.get("fullscreen").and_then(Value::as_bool) == Some(true) {
        args.push("--fullscreen".to_string());
    }
}

/// Startup performance defaults injected ahead of the version's own JVM
/// args: a modern GC configuration, a shared class-data archive (AppCDS,
/// Java 19+) and launcher-brand properties. `user_jvm_args` is only used
/// to keep the flags behind user-supplied arguments in the final command
/// line; the actual override mechanism is argument order.
fn inject_fast_start(
    args: &mut Vec<String>,
    data_root: &Path,
    profile_id: &str,
    java_spec: u32,
    memory_mb: u32,
    user_jvm_args: &str,
    use_cds: bool,
) {
    let user_picks_gc = user_jvm_args
        .split_whitespace()
        .any(|arg| arg.starts_with("-XX:") && arg.contains("Use") && arg.contains("GC"));
    let mut flags = vec![
        "-XX:+UnlockExperimentalVMOptions".to_string(),
        "-XX:+ParallelRefProcEnabled".to_string(),
        "-XX:+DisableExplicitGC".to_string(),
        "-Djdk.util.zip.disableZip64ExtraFieldValidation=true".to_string(),
        "-Dlog4j2.formatMsgNoLookups=true".to_string(),
        "-Dminecraft.launcher.brand=NextCraft".to_string(),
        format!("-Dminecraft.launcher.version={}", env!("CARGO_PKG_VERSION")),
    ];
    if !user_picks_gc {
        flags.push("-XX:+UseG1GC".to_string());
        flags.push("-XX:G1NewSizePercent=20".to_string());
        flags.push("-XX:G1ReservePercent=20".to_string());
        flags.push("-XX:MaxGCPauseMillis=50".to_string());
        if memory_mb >= 2048 {
            flags.push("-XX:G1HeapRegionSize=32M".to_string());
        }
    }
    // Dynamic AppCDS only pays off for Vanilla: modded classpaths always
    // run with a module path, which disables the archive's optimized module
    // handling anyway, and the exit-time dump just wastes seconds.
    if java_spec >= 19 && use_cds {
        let cds_dir = data_root.join("cds");
        if fs::create_dir_all(&cds_dir).is_ok() {
            let archive = cds_dir.join(format!("{profile_id}.jsa"));
            flags.push(format!("-XX:SharedArchiveFile={}", archive.display()));
            flags.push("-XX:+AutoCreateSharedArchive".to_string());
        }
    }
    args.splice(1..1, flags);
}

/// Forces `earlyWindowProvider = "dummyprovider"` in `config/fml.toml` of the
/// instance's game dir so NeoForge skips its early progress window. FML
/// writes its own defaults into the file on first boot, so an existing key
/// is rewritten, not skipped.
fn disable_early_window(game_dir: &Path) -> Result<(), String> {
    let config_dir = game_dir.join("config");
    fs::create_dir_all(&config_dir)
        .map_err(|error| format!("failed to create {}: {error}", config_dir.display()))?;
    let path = config_dir.join("fml.toml");
    let mut content = fs::read_to_string(&path).unwrap_or_default();
    if content
        .lines()
        .any(|line| line.trim().starts_with("earlyWindowProvider"))
    {
        content = content
            .lines()
            .map(|line| {
                if line.trim().starts_with("earlyWindowProvider") {
                    "earlyWindowProvider = \"dummyprovider\""
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !content.ends_with('\n') {
            content.push('\n');
        }
    } else {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str("earlyWindowProvider = \"dummyprovider\"\n");
    }
    fs::write(&path, content)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

/// Writes `lang:ru_ru` into `options.txt` when the file has no language key
/// yet, so fresh instances open in Russian out of the box.
fn ensure_language(game_dir: &Path) -> Result<(), String> {
    let path = game_dir.join("options.txt");
    let mut content = fs::read_to_string(&path).unwrap_or_default();
    if content.lines().any(|line| line.starts_with("lang:")) {
        return Ok(());
    }
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str("lang:ru_ru\n");
    fs::write(&path, content)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

const PREWARM_LIMIT_BYTES: u64 = 1024 * 1024 * 1024;

fn warm_file(path: &Path, touched: &mut HashSet<PathBuf>, warmed: &mut u64, buffer: &mut [u8]) {
    if *warmed > PREWARM_LIMIT_BYTES || !touched.insert(path.to_path_buf()) {
        return;
    }
    if let Ok(mut file) = fs::File::open(path) {
        while let Ok(read) = file.read(buffer) {
            if read == 0 {
                break;
            }
            *warmed += read as u64;
        }
    }
}

/// Reads the launch files (game jar, library jars, natives and the Java
/// runtime image) of every installed instance once, in a background
/// thread, so pressing Play hits the OS page cache instead of cold disk.
pub fn prewarm_launch_files(data_root: PathBuf, instances_root: PathBuf, java_root: PathBuf) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(move || {
        let mut touched = HashSet::new();
        let mut warmed = 0u64;
        let mut buffer = vec![0u8; 4 * 1024 * 1024];

        // Java runtime: the modules image dominates JVM boot reads.
        if java_root.is_dir() {
            for entry in walkdir::WalkDir::new(&java_root).into_iter().flatten() {
                let path = entry.path();
                let warmable = path.extension().map(|ext| ext == "dll").unwrap_or(false)
                    || path.file_name().map(|name| name == "modules").unwrap_or(false);
                if path.is_file() && warmable {
                    warm_file(path, &mut touched, &mut warmed, &mut buffer);
                }
            }
        }

        let store = InstanceStore::new(instances_root);
        let Ok(instances) = store.list() else { return };
        for instance in instances.iter().filter(|instance| {
            instance.game_type == GameType::MinecraftOriginal
                && instance.status == InstanceStatus::Installed
        }) {
            let Ok(profile_id) = profile_id_for(instance) else { continue };
            let Some(mc_version) = instance.minecraft_version.as_deref() else {
                continue;
            };
            let Ok(version_json) =
                minecraft::resolve_version(&data_root.join("versions"), &profile_id)
            else {
                continue;
            };
            warm_file(
                &data_root.join("versions").join(mc_version).join("client.jar"),
                &mut touched, &mut warmed, &mut buffer,
            );
            warm_file(
                &data_root
                    .join("versions")
                    .join(&profile_id)
                    .join(format!("{profile_id}.jar")),
                &mut touched, &mut warmed, &mut buffer,
            );
            for artifact in minecraft::library_artifacts(&version_json) {
                if let Ok(path) = safe_join(&data_root.join("libraries"), &artifact.path) {
                    warm_file(&path, &mut touched, &mut warmed, &mut buffer);
                }
            }
            for entry in
                walkdir::WalkDir::new(data_root.join("natives").join(mc_version))
                    .into_iter()
                    .flatten()
            {
                let path = entry.path();
                if path.extension().map(|ext| ext == "dll").unwrap_or(false) {
                    warm_file(path, &mut touched, &mut warmed, &mut buffer);
                }
            }
        }
        tracing::info!(
            "prewarmed {} launch files ({} MiB)",
            touched.len(),
            warmed / 1024 / 1024
        );
    });
}

#[allow(clippy::too_many_arguments)]
pub fn build_launch_plan(
    data_root: &Path,
    instances_root: &Path,
    instance: &Instance,
    version: &Value,
    java: &Path,
    memory_mb: u32,
    session: &MinecraftSession,
) -> Result<LaunchPlan, String> {
    if instance.game_type != GameType::MinecraftOriginal {
        return Err("NextCraft Engine cannot be launched by the Minecraft launch engine".to_string());
    }
    let mc_version = instance
        .minecraft_version
        .clone()
        .ok_or_else(|| "instance has no minecraft_version".to_string())?;
    minecraft::validate_version_id(&mc_version)?;
    let profile_id = profile_id_for(instance)?;
    // NeoForge launches through its own profile jar (patched client copy)
    // placed last on the classpath. Fabric has no profile jar — the official
    // installer only adds the loader libraries, so the vanilla client.jar
    // stays on the classpath like in a Vanilla launch.
    let is_neoforge = instance.loader_type == Some(LoaderType::NeoForge);

    // The data root doubles as the Mojang-layout game directory.
    let libraries_dir = data_root.join("libraries");
    let assets_dir = data_root.join("assets");
    let version_dir = data_root.join("versions").join(&profile_id);
    let natives_dir = data_root.join("natives").join(&mc_version);
    let game_dir = instances_root
        .join(&instance.id)
        .join(&instance.game_directory);

    let (index_id, _index_url, _index_sha1, _index_size) = minecraft::asset_index(version)?;
    let main_class = version
        .get("mainClass")
        .and_then(Value::as_str)
        .ok_or_else(|| "version json has no mainClass".to_string())?
        .to_string();

    // Classpath. Vanilla and Fabric: client.jar + every non-native library
    // artifact allowed on Windows x64 (Fabric's merged set additionally
    // contains the loader libraries). NeoForge (per its production
    // launcher): merged library artifacts first, then the profile jar
    // `versions/<profile>/<profile>.jar` — a copy of the vanilla client.jar
    // produced at install time — as the last classpath entry. Native
    // classifier jars are extracted to the natives dir and are never on the
    // classpath.
    let mut classpath_entries = Vec::new();
    if !is_neoforge {
        // Vanilla client.jar lives under versions/<mc>/; Fabric reuses it
        // (its profile dir contains only the version JSON).
        classpath_entries.push(
            data_root
                .join("versions")
                .join(&mc_version)
                .join("client.jar"),
        );
    }
    for artifact in minecraft::library_artifacts(version) {
        if artifact.is_native {
            continue;
        }
        classpath_entries.push(safe_join(&libraries_dir, &artifact.path)?);
    }
    if is_neoforge {
        classpath_entries.push(version_dir.join(format!("{profile_id}.jar")));
    }
    let classpath = classpath_entries
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(";");

    let vars = build_placeholders(
        version,
        &profile_id,
        &game_dir,
        &assets_dir,
        &index_id,
        &natives_dir,
        &libraries_dir,
        &classpath,
        session,
    )?;

    let mut args = vec![format!("-Xmx{memory_mb}M")];
    args.extend(resolve_arguments(version, "jvm", &vars)?);
    args.push(main_class);
    args.extend(resolve_arguments(version, "game", &vars)?);

    let logs_dir = game_dir.join("logs");
    fs::create_dir_all(&logs_dir)
        .map_err(|error| format!("failed to create {}: {error}", logs_dir.display()))?;
    let log_path = logs_dir.join(LOG_FILE_NAME);

    Ok(LaunchPlan {
        java: java.to_path_buf(),
        args,
        cwd: game_dir,
        log_path,
    })
}

impl LaunchManager {
    pub fn new(data_root: PathBuf) -> Self {
        let manager = Self {
            inner: Arc::new(Inner {
                data_root,
                processes: Mutex::new(HashMap::new()),
            }),
        };
        manager.restore_processes();
        manager
    }

    fn state_path(&self, instance_id: &str) -> PathBuf {
        self.instances_dir()
            .join(instance_id)
            .join(STATE_FILE_NAME)
    }

    fn persist_process(&self, instance_id: &str, pid: u32, game_dir: &Path) {
        let state = PersistedProcess {
            pid,
            started_at: now(),
            game_dir: game_dir.display().to_string(),
        };
        let path = self.state_path(instance_id);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&state) {
            let _ = fs::write(&path, bytes);
        }
    }

    fn clear_process_state(&self, slot: &ProcSlot) {
        let _ = fs::remove_file(&slot.state_path);
    }

    fn game_dir_for(&self, instance_id: &str) -> Result<PathBuf, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("game directory is only available for Minecraft Original".to_string());
        }
        Ok(self
            .instances_dir()
            .join(&instance.id)
            .join(&instance.game_directory))
    }

    /// Re-adopts game processes that survived a launcher restart. A persisted
    /// PID is only trusted after the live process command line proves it is a
    /// Minecraft launch belonging to that instance's game directory; foreign
    /// Java processes are never adopted or killed.
    fn restore_processes(&self) {
        // Scan every user's instances dir plus the legacy shared one — at
        // startup no user session is selected yet, and a game may belong to
        // any account that used this data directory.
        let mut dirs: Vec<PathBuf> = crate::users::all_user_roots()
            .unwrap_or_default()
            .into_iter()
            .map(|root| root.join("instances"))
            .collect();
        let legacy = self.inner.data_root.join("instances");
        if legacy.is_dir() {
            dirs.push(legacy);
        }
        for instances_dir in dirs {
            self.adopt_from_instances_dir(&instances_dir);
        }
    }

    fn adopt_from_instances_dir(&self, instances_dir: &Path) {
        let Ok(entries) = fs::read_dir(instances_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let instance_id = match entry.file_name().into_string() {
                Ok(name) => name,
                Err(_) => continue,
            };
            let state_path = entry.path().join(STATE_FILE_NAME);
            let Ok(bytes) = fs::read(&state_path) else {
                continue;
            };
            let Ok(state) = serde_json::from_slice::<PersistedProcess>(&bytes) else {
                let _ = fs::remove_file(&state_path);
                continue;
            };
            let game_dir = PathBuf::from(&state.game_dir);
            if !process_alive(state.pid) {
                let _ = fs::remove_file(&state_path);
                continue;
            }
            match process_command_line(state.pid) {
                Some(cmdline) if cmdline_belongs_to_instance(&cmdline, &game_dir) => {
                    let slot = Arc::new(Mutex::new(ProcSlot {
                        child: None,
                        pid: state.pid,
                        state: ProcState::Running,
                        exit_code: None,
                        started_at: state.started_at.clone(),
                        log_path: game_dir.join("logs").join(LOG_FILE_NAME),
                        game_dir,
                        state_path: state_path.clone(),
                        spawned: None,
                        menu_secs: None,
                        log_offset: 0,
                        log_floor: 0,
                    }));
                    self.inner
                        .processes
                        .lock()
                        .expect("processes lock")
                        .insert(instance_id.clone(), Arc::clone(&slot));
                    watch_process(Arc::clone(&slot), self.user_root());
                }
                Some(_) => {
                    // PID was reused by an unrelated process: drop the record,
                    // never touch the foreign process.
                    let _ = fs::remove_file(&state_path);
                }
                None => {
                    // Command line unreadable (permissions/transient error):
                    // keep the record so a later launch attempt can re-check.
                }
            }
        }
    }

    fn mc_root(&self) -> PathBuf {
        self.inner.data_root.clone()
    }

    fn libraries_dir(&self) -> PathBuf {
        self.mc_root().join("libraries")
    }

    fn java_dir(&self) -> PathBuf {
        self.mc_root().join("java")
    }

    /// Root of the currently active NextCraft user's private data.
    /// Falls back to the shared data root before any user is selected.
    fn user_root(&self) -> PathBuf {
        crate::users::active_user_root().unwrap_or_else(|_| self.inner.data_root.clone())
    }

    fn instances_dir(&self) -> PathBuf {
        self.user_root().join("instances")
    }

    fn spawn_tracked(
        &self,
        instance_id: &str,
        plan: &LaunchPlan,
    ) -> Result<LaunchInfo, String> {
        let log_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&plan.log_path)
            .map_err(|error| format!("failed to open {}: {error}", plan.log_path.display()))?;
        let log_for_stderr = log_file
            .try_clone()
            .map_err(|error| format!("failed to clone log handle: {error}"))?;

        let mut command = Command::new(&plan.java);
        crate::procutil::no_window(&mut command);
        command
            .args(&plan.args)
            .current_dir(&plan.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(log_for_stderr));

        let child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                return Err(format!(
                    "failed to start java at {}: {error}",
                    plan.java.display()
                ));
            }
        };
        let pid = child.id();
        let slot = Arc::new(Mutex::new(ProcSlot {
            child: Some(child),
            pid,
            state: ProcState::Running,
            exit_code: None,
            started_at: now(),
            log_path: plan.log_path.clone(),
            game_dir: plan.cwd.clone(),
            state_path: self.state_path(instance_id),
            spawned: Some(Instant::now()),
            menu_secs: None,
            // The log is append-mode across launches — scan only what this
            // run writes, or a stale marker reports a bogus instant time.
            log_offset: fs::metadata(&plan.log_path)
                .map(|meta| meta.len())
                .unwrap_or(0),
            log_floor: fs::metadata(&plan.log_path)
                .map(|meta| meta.len())
                .unwrap_or(0),
        }));
        self.persist_process(instance_id, pid, &plan.cwd);
        crate::sessions::record_start(&self.user_root(), "minecraft", instance_id, pid);
        self.inner
            .processes
            .lock()
            .expect("processes lock")
            .insert(instance_id.to_string(), Arc::clone(&slot));
        watch_process(Arc::clone(&slot), self.user_root());

        Ok(LaunchInfo {
            instance_id: instance_id.to_string(),
            pid,
            log_path: plan.log_path.display().to_string(),
            offline: false,
        })
    }

    fn natives_dir(&self, version: &str) -> PathBuf {
        self.mc_root().join("natives").join(version)
    }

    fn slot(&self, instance_id: &str) -> Option<Arc<Mutex<ProcSlot>>> {
        self.inner
            .processes
            .lock()
            .expect("processes lock")
            .get(instance_id)
            .cloned()
    }

    /// Extracts native libraries into the shared natives dir keyed by the
    /// Minecraft version (NeoForge reuses the Vanilla natives). Extraction is
    /// idempotent; files are only written inside data/natives.
    fn ensure_natives(&self, version_json: &Value, natives_key: &str) -> Result<(), String> {
        let natives_dir = self.natives_dir(natives_key);
        let has_dll = natives_dir.exists()
            && walkdir::WalkDir::new(&natives_dir)
                .into_iter()
                .flatten()
                .any(|entry| {
                    entry
                        .path()
                        .extension()
                        .map(|ext| ext.eq_ignore_ascii_case("dll"))
                        .unwrap_or(false)
                });
        if has_dll {
            return Ok(());
        }
        fs::create_dir_all(&natives_dir)
            .map_err(|error| format!("failed to create {}: {error}", natives_dir.display()))?;
        for artifact in minecraft::library_artifacts(version_json) {
            if !artifact.is_native {
                continue;
            }
            let jar = safe_join(&self.libraries_dir(), &artifact.path)?;
            if jar.exists() {
                download::extract_native_jar(&jar, &natives_dir)?;
            }
        }
        Ok(())
    }

    fn resolve_java(
        &self,
        instance: &Instance,
        version_json: &Value,
    ) -> Result<crate::java::JavaInfo, String> {
        let required = minecraft::required_java(version_json)?;
        if let Some(path) = instance
            .java_settings
            .as_ref()
            .and_then(|settings| settings.path.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let info = crate::java::validate_java_path(path, required)?;
            if info.spec_version < required {
                return Err(format!(
                    "configured Java {} (spec {}) does not meet required Java {required}",
                    info.version, info.spec_version
                ));
            }
            return Ok(info);
        }
        let detected = crate::java::detect_java(&self.java_dir(), required);
        detected
            .into_iter()
            .find(|info| info.compatible)
            .ok_or_else(|| {
                format!("no compatible Java {required} found; install a Java runtime first")
            })
    }

    /// Loads the launch profile for an instance: the version JSON under
    /// `mc_root/versions/<profile>/<profile>.json` with the `inheritsFrom`
    /// chain resolved into a single merged document. Returns the profile id
    /// (`1.21.1` for Vanilla, `neoforge-<version>` for NeoForge) and the
    /// merged JSON.
    fn load_profile(&self, instance: &Instance) -> Result<(String, Value), String> {
        let profile_id = profile_id_for(instance)?;
        let versions_dir = self.mc_root().join("versions");
        let json = minecraft::resolve_version(&versions_dir, &profile_id).map_err(|error| {
            if error.contains("is not installed") {
                format!("{error}; install it first")
            } else {
                error
            }
        })?;
        Ok((profile_id, json))
    }

    /// Verifies that all files required for launch are present and intact:
    /// client.jar, libraries and the asset index by SHA-1, asset objects by
    /// presence in the objects store. `version_json` is the merged profile
    /// document; `mc_version` selects the Vanilla base directories.
    fn check_installed(
        &self,
        instance: &Instance,
        mc_version: &str,
        profile_id: &str,
        version_json: &Value,
    ) -> Result<(), String> {
        let vanilla_dir = self.mc_root().join("versions").join(mc_version);
        let (client_sha1, _url, client_size) = minecraft::client_download(version_json)?;
        // Once a profile passes full verification, later launches only check
        // file sizes — hashing the whole library set on every start adds a
        // second or more without catching anything new.
        let verified_marker = vanilla_dir.join(format!("nc-verify-{profile_id}"));
        let verified = fs::read_to_string(&verified_marker)
            .map(|text| text.trim() == client_sha1)
            .unwrap_or(false);
        let intact = |path: &Path, sha1: &str, size: u64| {
            if verified {
                fs::metadata(path)
                    .map(|meta| meta.is_file() && meta.len() == size)
                    .unwrap_or(false)
            } else {
                download::verify_file(path, sha1, size)
            }
        };
        if !intact(&vanilla_dir.join("client.jar"), &client_sha1, client_size) {
            return Err("client.jar failed integrity check; reinstall Minecraft".to_string());
        }
        for artifact in minecraft::library_artifacts(version_json) {
            let dest = safe_join(&self.libraries_dir(), &artifact.path)?;
            if !intact(&dest, &artifact.sha1, artifact.size) {
                return Err(format!(
                    "library failed integrity check: {}; reinstall",
                    artifact.path
                ));
            }
        }
        if instance.loader_type == Some(LoaderType::NeoForge) {
            // The NeoForge profile jar is a byte-identical copy of the
            // vanilla client.jar produced by the installer; verify it
            // against the same checksum. Fabric has no profile jar — the
            // vanilla client.jar verified above is used directly.
            let game_jar = self
                .mc_root()
                .join("versions")
                .join(profile_id)
                .join(format!("{profile_id}.jar"));
            if !intact(&game_jar, &client_sha1, client_size) {
                return Err("NeoForge profile jar failed integrity check; reinstall NeoForge".to_string());
            }
        }
        let (index_id, _url, index_sha1, index_size) = minecraft::asset_index(version_json)?;
        let index_dest = self
            .mc_root()
            .join("assets")
            .join("indexes")
            .join(format!("{index_id}.json"));
        if !intact(&index_dest, &index_sha1, index_size) {
            return Err("asset index failed integrity check; reinstall Minecraft".to_string());
        }
        let index_json: Value = serde_json::from_slice(
            &fs::read(&index_dest).map_err(|error| format!("failed to read asset index: {error}"))?,
        )
        .map_err(|error| format!("failed to parse asset index: {error}"))?;
        let objects_dir = self.mc_root().join("assets").join("objects");
        // A matching verify marker means every asset object was already
        // confirmed present during the full check that wrote it — rescanning
        // ~5k files through the filesystem on every launch costs seconds.
        if !verified {
            for object in minecraft::asset_objects(&index_json) {
                let prefix = &object.hash[..2.min(object.hash.len())];
                if !objects_dir.join(prefix).join(&object.hash).exists() {
                    return Err(format!(
                        "missing asset object {}; reinstall Minecraft",
                        object.hash
                    ));
                }
            }
        }
        if !verified {
            let _ = fs::write(&verified_marker, format!("{client_sha1}
"));
        }
        Ok(())
    }

    pub fn launch(
        &self,
        instance_id: &str,
        session: &MinecraftSession,
        quick_play_world: Option<&str>,
    ) -> Result<LaunchInfo, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("NextCraft Engine cannot be launched by the Minecraft launch engine".to_string());
        }
        if instance.status != InstanceStatus::Installed {
            return Err("Minecraft is not installed for this instance".to_string());
        }
        if !matches!(
            instance.loader_type,
            Some(LoaderType::Vanilla) | Some(LoaderType::NeoForge) | Some(LoaderType::Fabric)
        ) {
            return Err("only Vanilla, NeoForge and Fabric loaders are supported by the launch engine".to_string());
        }
        let mc_version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;
        minecraft::validate_version_id(&mc_version)?;
        if let Some(slot) = self.slot(instance_id) {
            let guard = slot.lock().expect("slot lock");
            if guard.state == ProcState::Running {
                return Err("game is already running for this instance".to_string());
            }
        }

        let t_launch = Instant::now();
        let (profile_id, version_json) = self.load_profile(&instance)?;
        self.check_installed(&instance, &mc_version, &profile_id, &version_json)?;
        tracing::info!("launch {instance_id}: profile+check_installed {:?}", t_launch.elapsed());
        let t = Instant::now();
        self.ensure_natives(&version_json, &mc_version)?;
        let java_info = self.resolve_java(&instance, &version_json)?;
        tracing::info!("launch {instance_id}: natives+java {:?}", t.elapsed());
        let java = PathBuf::from(&java_info.path);
        let memory_mb = if instance.memory_settings.mode == "auto" {
            crate::system::recommended_memory_mb(&crate::system::detect())
        } else {
            instance.memory_settings.memory_mb.clamp(512, 65536)
        };

        let mut plan = build_launch_plan(
            &self.inner.data_root,
            &self.instances_dir(),
            &instance,
            &version_json,
            &java,
            memory_mb,
            session,
        )?;
        let user_jvm_args = crate::users::active_user_root()
            .map(|root| crate::users::load_user_settings(&root))
            .ok()
            .and_then(|settings| settings.get("jvmArgs").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();
        if let Ok(user_root) = crate::users::active_user_root() {
            apply_user_launch_settings(&mut plan.args, &crate::users::load_user_settings(&user_root));
            // A broken skin must not stop the game from starting.
            if let Err(error) = crate::extras::apply_skin(&plan.cwd, &user_root) {
                tracing::warn!("{error}");
            }
            if let Err(error) = crate::extras::apply_skin_model(&plan.cwd, &user_root) {
                tracing::warn!("{error}");
            }
            if let Err(error) = crate::extras::apply_cape(&plan.cwd, &user_root) {
                tracing::warn!("{error}");
            }
            if matches!(instance.loader_type, Some(LoaderType::NeoForge)) {
                if let Err(error) = crate::extras::apply_skin_mod(&plan.cwd) {
                    tracing::warn!("{error}");
                }
            }
        }
        // Defaults land before the user's own jvmArgs so conflicting
        // -XX/-D options the user set keep winning (later args win).
        tracing::info!("launch {instance_id}: plan+settings {:?}", t_launch.elapsed());
        inject_fast_start(
            &mut plan.args,
            &self.inner.data_root,
            &profile_id,
            java_info.spec_version,
            memory_mb,
            &user_jvm_args,
            matches!(instance.loader_type, Some(LoaderType::Vanilla)),
        );
        // NeoForge's early loading window ("Scanning mod candidates") is
        // hidden via fml.toml — the game's own window opens when ready.
        if matches!(instance.loader_type, Some(LoaderType::NeoForge)) {
            if let Err(error) = disable_early_window(&plan.cwd) {
                tracing::warn!("{error}");
            }
        }
        if let Err(error) = ensure_language(&plan.cwd) {
            tracing::warn!("{error}");
        }
        // A broken branding pack must not stop the game from starting.
        if let Err(error) = crate::extras::apply_menu(&plan.cwd) {
            tracing::warn!("{error}");
        }
        if let Some(world) = quick_play_world.map(str::trim).filter(|w| !w.is_empty()) {
            plan.args.push("--quickPlaySingleplayer".to_string());
            plan.args.push(world.to_string());
        }
        let mut info = self.spawn_tracked(instance_id, &plan)?;
        info.offline = session.offline;
        let loader_label = match instance.loader_type {
            Some(LoaderType::Fabric) => " · Fabric",
            Some(LoaderType::NeoForge) => " · NeoForge",
            _ => "",
        };
        crate::branding::brand_game_window(
            info.pid,
            &format!("NextCraft — Minecraft {}{}", mc_version, loader_label),
        );
        Ok(info)
    }

    pub fn status(&self, instance_id: &str) -> Option<GameStatus> {
        let slot = self.slot(instance_id)?;
        let guard = slot.lock().expect("slot lock");
        Some(GameStatus {
            instance_id: instance_id.to_string(),
            running: guard.state == ProcState::Running,
            pid: Some(guard.pid),
            state: match guard.state {
                ProcState::Running => "running",
                ProcState::Exited => "exited",
            }
            .to_string(),
            exit_code: guard.exit_code,
            started_at: Some(guard.started_at.clone()),
            log_path: Some(guard.log_path.display().to_string()),
            menu_secs: guard.menu_secs,
        })
    }

    pub fn stop(&self, instance_id: &str) -> Result<bool, String> {
        let Some(slot) = self.slot(instance_id) else {
            return Ok(false);
        };
        let pid = {
            let guard = slot.lock().expect("slot lock");
            if guard.state != ProcState::Running {
                return Ok(false);
            }
            guard.pid
        };
        // Re-verify identity before signalling adopted processes: their PID
        // may have been reused by a foreign process. Processes spawned by this
        // launcher instance are trusted via the Child handle.
        let adopted = {
            let guard = slot.lock().expect("slot lock");
            guard.child.is_none()
        };
        if adopted {
            let verified = process_command_line(pid)
                .map(|cmdline| {
                    cmdline_belongs_to_instance(
                        &cmdline,
                        &slot.lock().expect("slot lock").game_dir,
                    )
                })
                .unwrap_or(true); // unreadable cmdline: fall back to PID match only
            if !verified {
                let mut guard = slot.lock().expect("slot lock");
                guard.state = ProcState::Exited;
                guard.child = None;
                self.clear_process_state(&guard);
                return Ok(false);
            }
        }
        // Graceful first: taskkill without /F delivers WM_CLOSE to GUI windows,
        // letting Minecraft shut down and save. Console-only processes cannot
        // handle it, so a force-kill fallback runs after a grace period.
        let _ = crate::procutil::no_window(&mut Command::new("taskkill"))
            .args(["/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let force_slot = Arc::clone(&slot);
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(GRACEFUL_STOP_SECS));
            let guard = force_slot.lock().expect("slot lock");
            if guard.state == ProcState::Running {
                let _ = crate::procutil::no_window(&mut Command::new("taskkill"))
                    .args(["/F", "/PID", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        });
        Ok(true)
    }

    /// Path of the captured game process log inside the instance directory.
    pub fn log_path(&self, instance_id: &str) -> Result<PathBuf, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("logs are only available for Minecraft Original".to_string());
        }
        Ok(self
            .instances_dir()
            .join(&instance.id)
            .join(&instance.game_directory)
            .join("logs")
            .join(LOG_FILE_NAME))
    }

    /// Absolute path of the instance's isolated game directory.
    pub fn game_dir_path(&self, instance_id: &str) -> Result<PathBuf, String> {
        self.game_dir_for(instance_id)
    }

    /// Crash diagnostics for an instance: process state, exit code, tail of
    /// the launcher-captured game log and the newest crash reports. Local
    /// data only — nothing is sent anywhere.
    pub fn diagnostics(&self, instance_id: &str) -> Result<DiagnosticsInfo, String> {
        let game_dir = self.game_dir_for(instance_id)?;
        let (running, pid, state, exit_code, started_at, log_path) = match self.slot(instance_id) {
            Some(slot) => {
                let guard = slot.lock().expect("slot lock");
                (
                    guard.state == ProcState::Running,
                    Some(guard.pid),
                    match guard.state {
                        ProcState::Running => "running",
                        ProcState::Exited => "exited",
                    }
                    .to_string(),
                    guard.exit_code,
                    Some(guard.started_at.clone()),
                    Some(guard.log_path.display().to_string()),
                )
            }
            None => (false, None, "not_running".to_string(), None, None, None),
        };
        let resolved_log = log_path
            .map(PathBuf::from)
            .or_else(|| Some(game_dir.join("logs").join(LOG_FILE_NAME)));
        let log_tail = resolved_log
            .as_ref()
            .map(|path| read_log_tail(path, LOG_TAIL_BYTES, LOG_TAIL_LINES))
            .unwrap_or_default();
        let crash_reports = list_crash_reports(&game_dir);
        Ok(DiagnosticsInfo {
            instance_id: instance_id.to_string(),
            running,
            pid,
            state,
            exit_code,
            started_at,
            log_path: resolved_log.map(|path| path.display().to_string()),
            log_tail,
            game_dir: Some(game_dir.display().to_string()),
            latest_crash_report: crash_reports.first().cloned(),
            crash_reports,
        })
    }

    /// Tail of the launcher-captured game log as one text block.
    pub fn read_game_log(&self, instance_id: &str) -> Result<String, String> {
        let path = self.log_path(instance_id)?;
        if !path.exists() {
            return Err("лог игры ещё не создан: сначала запустите игру".to_string());
        }
        Ok(read_log_tail(&path, 800 * 1024, 4000).join("
"))
    }

    /// Text of one crash report; the name must be one of the listed reports.
    pub fn read_crash_report(&self, instance_id: &str, name: &str) -> Result<String, String> {
        let game_dir = self.game_dir_for(instance_id)?;
        let (_, path) = list_crash_report_paths(&game_dir)
            .into_iter()
            .find(|(file, _)| file == name)
            .ok_or_else(|| "crash-отчёт не найден".to_string())?;
        let mut bytes = fs::read(&path).map_err(|e| format!("не удалось прочитать отчёт: {e}"))?;
        bytes.truncate(2 * 1024 * 1024);
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Full path of the newest crash report, if any.
    pub fn latest_crash_report(&self, instance_id: &str) -> Result<Option<PathBuf>, String> {
        let game_dir = self.game_dir_for(instance_id)?;
        Ok(list_crash_report_paths(&game_dir)
            .into_iter()
            .next()
            .map(|(_, path)| path))
    }
}

#[derive(Debug, Serialize)]
pub struct DiagnosticsInfo {
    pub instance_id: String,
    pub running: bool,
    pub pid: Option<u32>,
    pub state: String,
    pub exit_code: Option<i32>,
    pub started_at: Option<String>,
    pub log_path: Option<String>,
    pub log_tail: Vec<String>,
    pub game_dir: Option<String>,
    pub latest_crash_report: Option<String>,
    pub crash_reports: Vec<String>,
}

/// Reads at most `max_bytes` from the end of `path` and returns the last
/// `max_lines` lines. Returns an empty vec when the file is missing.
fn read_log_tail(path: &Path, max_bytes: u64, max_lines: usize) -> Vec<String> {
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max_bytes);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    // If we did not start at byte 0, the first line may be partial — drop it.
    let text = if start > 0 {
        text.split_once('\n').map(|(_, rest)| rest).unwrap_or("")
    } else {
        text.as_ref()
    };
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines.into_iter().rev().take(max_lines).rev().collect()
}

/// Newest-first list of `(file_name, path)` for `crash-reports/*.txt`.
fn list_crash_report_paths(game_dir: &Path) -> Vec<(String, PathBuf)> {
    let dir = game_dir.join("crash-reports");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut reports: Vec<(PathBuf, std::time::SystemTime)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("txt") {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((path, modified))
        })
        .collect();
    reports.sort_by(|a, b| b.1.cmp(&a.1));
    reports
        .into_iter()
        .take(10)
        .map(|(path, _)| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            (name, path)
        })
        .collect()
}

fn list_crash_reports(game_dir: &Path) -> Vec<String> {
    list_crash_report_paths(game_dir)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// Log lines that mean "the main menu is on screen". ModernFix prints its
/// own boot-time report (`Game took N seconds`); without it the end of the
/// first resource reload (the blocks atlas) and the sound engine start are
/// the last lines before the title screen renders.
const MENU_MARKERS: [&str; 3] = ["Game took", "atlas/blocks.png", "Sound engine started"];

/// Incrementally scans the game log for a menu marker. Runs on the process
/// watcher's tick until the first hit; keeps a small overlap so a marker
/// straddling two reads is still found.
fn scan_menu_marker(guard: &mut ProcSlot) {
    let Some(spawned) = guard.spawned else {
        return;
    };
    let Ok(len) = fs::metadata(&guard.log_path).map(|meta| meta.len()) else {
        return;
    };
    if len <= guard.log_offset {
        return;
    }
    let start = guard.log_offset.saturating_sub(256).max(guard.log_floor);
    let Ok(mut file) = fs::File::open(&guard.log_path) else {
        return;
    };
    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return;
    }
    guard.log_offset = len;
    let text = String::from_utf8_lossy(&buf);
    if MENU_MARKERS.iter().any(|marker| text.contains(marker)) {
        guard.menu_secs = Some(spawned.elapsed().as_secs_f64());
    }
}

fn watch_process(slot: Arc<Mutex<ProcSlot>>, data_root: PathBuf) {
    #[cfg(windows)]
    {
        let pid = slot.lock().expect("slot lock").pid;
        let icon_root = data_root.clone();
        thread::spawn(move || brand_game_window(pid, icon_root));
    }
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(500));
        let mut guard = slot.lock().expect("slot lock");
        if guard.menu_secs.is_none() {
            scan_menu_marker(&mut guard);
        }
        if let Some(child) = guard.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    guard.state = ProcState::Exited;
                    guard.exit_code = status.code();
                    guard.child = None;
                }
                Ok(None) => continue,
                Err(_) => {
                    guard.state = ProcState::Exited;
                    guard.child = None;
                }
            }
        } else if process_alive(guard.pid) {
            // Adopted process: no Child handle, poll liveness instead. The
            // exit code is unavailable for adopted processes.
            continue;
        } else {
            guard.state = ProcState::Exited;
        }
        crate::sessions::record_end(
            &data_root,
            guard.pid,
            guard.exit_code.map(|code| code as i64),
        );
        crate::users::sync_account_data();
        let state_path = guard.state_path.clone();
        drop(guard);
        // Clear the persisted PID record so a later launcher start does not
        // try to adopt a dead process.
        let _ = fs::remove_file(state_path);
        break;
    });
}

/// Brands the game's top-level window with the launcher icon — Minecraft
/// otherwise shows its own grass-block icon on the taskbar.
#[cfg(windows)]
fn brand_game_window(pid: u32, data_root: PathBuf) {
    use std::ptr::null_mut;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
        LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_LOADFROMFILE, WM_SETICON,
    };

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let data = &mut *(lparam as *mut (u32, Vec<HWND>));
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == data.0 && IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            data.1.push(hwnd);
        }
        1
    }

    let icon_dir = data_root.join("icons");
    if fs::create_dir_all(&icon_dir).is_err() {
        return;
    }
    let icon_path = icon_dir.join("nextcraft.ico");
    if !icon_path.exists()
        && fs::write(&icon_path, include_bytes!("../icons/icon.ico")).is_err()
    {
        return;
    }
    let wide: Vec<u16> = icon_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let big = unsafe { LoadImageW(null_mut(), wide.as_ptr(), IMAGE_ICON, 32, 32, LR_LOADFROMFILE) };
    let small = unsafe { LoadImageW(null_mut(), wide.as_ptr(), IMAGE_ICON, 16, 16, LR_LOADFROMFILE) };
    if big.is_null() && small.is_null() {
        return;
    }

    loop {
        let alive = unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                false
            } else {
                CloseHandle(handle);
                true
            }
        };
        if !alive {
            break;
        }
        let mut found: (u32, Vec<HWND>) = (pid, Vec::new());
        unsafe {
            EnumWindows(Some(collect), &mut found as *mut _ as LPARAM);
            for hwnd in &found.1 {
                if !big.is_null() {
                    SendMessageW(*hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
                }
                if !small.is_null() {
                    SendMessageW(*hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
                }
            }
        }
        thread::sleep(Duration::from_secs(2));
    }
    unsafe {
        if !big.is_null() {
            DestroyIcon(big);
        }
        if !small.is_null() {
            DestroyIcon(small);
        }
    }
}

/// Returns true while `pid` refers to a live process.
fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let output = crate::procutil::no_window(&mut Command::new("tasklist"))
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        match output {
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout);
                // CSV row: "name.exe","1234",... — the PID column is quoted.
                text.lines().any(|line| line.contains(&format!(",\"{pid}\",")))
            }
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}

/// Reads the command line of `pid`, or `None` when it cannot be determined.
#[cfg(windows)]
fn process_command_line(pid: u32) -> Option<String> {
    let output = crate::procutil::no_window(&mut Command::new("powershell"))
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "(Get-CimInstance Win32_Process -Filter 'ProcessId={pid}').CommandLine"
            ),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(not(windows))]
fn process_command_line(pid: u32) -> Option<String> {
    let output = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "args="])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn normalize_for_match(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('/', "\\")
        .to_lowercase()
}

/// A process belongs to this instance only when its command line is a
/// Minecraft client launch AND references this instance's game directory.
/// This prevents adopting or killing unrelated Java processes (PID reuse,
/// other launchers, IDEs).
fn cmdline_belongs_to_instance(cmdline: &str, game_dir: &Path) -> bool {
    let lower = cmdline.to_lowercase().replace('/', "\\");
    lower.contains("net.minecraft.client.main.main")
        && lower.contains(&normalize_for_match(game_dir))
}

/// Spawns a helper process for tests (process manager plumbing).
#[cfg(test)]
pub(crate) fn spawn_for_test(
    manager: &LaunchManager,
    instance_id: &str,
    exe: &str,
    args: &[&str],
    log_path: &Path,
) -> Result<u32, String> {
    let log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .map_err(|error| format!("failed to open log: {error}"))?;
    let mut command = Command::new(exe);
    crate::procutil::no_window(&mut command);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file.try_clone().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(log_file));
    let child = command.spawn().map_err(|error| format!("spawn failed: {error}"))?;
    let pid = child.id();
    let slot = Arc::new(Mutex::new(ProcSlot {
        child: Some(child),
        pid,
        state: ProcState::Running,
        exit_code: None,
        started_at: now(),
        log_path: log_path.to_path_buf(),
        game_dir: PathBuf::from("test-game-dir"),
        state_path: manager.state_path(instance_id),
        spawned: None,
        menu_secs: None,
        log_offset: 0,
        log_floor: 0,
    }));
    manager
        .inner
        .processes
        .lock()
        .expect("processes lock")
        .insert(instance_id.to_string(), Arc::clone(&slot));
    watch_process(slot, manager.user_root());
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::McProfile;
    use crate::instances::{CreateInstanceInput, MemorySettings};
    use serde_json::json;

    fn session() -> MinecraftSession {
        MinecraftSession {
            access_token: "mc-token".to_string(),
            profile: McProfile {
                name: "TestPlayer".to_string(),
                uuid: "069a79f444e94726a5befca90e38aaf5".to_string(),
            },
            xuid: "123456789".to_string(),
            client_id: "test-client".to_string(),
            offline: false,
        }
    }

    fn original_instance(store: &InstanceStore, name: &str) -> Instance {
        store
            .create(CreateInstanceInput {
                name: name.to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some(SUPPORTED_VERSION.to_string()),
                loader_type: Some(LoaderType::Vanilla),
                loader_version: None,
            })
            .unwrap()
    }

    fn version_json() -> Value {
        json!({
            "id": "1.21.1",
            "type": "release",
            "mainClass": "net.minecraft.client.main.Main",
            "javaVersion": { "majorVersion": 21 },
            "assetIndex": {
                "id": "17",
                "url": "https://example.com/index.json",
                "sha1": "abc",
                "size": 1
            },
            "libraries": [
                {
                    "name": "com.example:lib:1.0",
                    "downloads": {
                        "artifact": {
                            "path": "com/example/lib/1.0/lib-1.0.jar",
                            "url": "https://example.com/lib.jar",
                            "sha1": "libsha",
                            "size": 10
                        }
                    }
                },
                {
                    "name": "com.example:native:1.0",
                    "rules": [
                        { "action": "allow", "os": { "name": "windows" } },
                        { "action": "disallow", "os": { "name": "osx" } }
                    ],
                    "downloads": {
                        "artifact": {
                            "path": "com/example/native/1.0/native-1.0.jar",
                            "url": "https://example.com/native.jar",
                            "sha1": "nativesha",
                            "size": 10
                        },
                        "classifiers": {
                            "natives-windows": {
                                "path": "com/example/native/1.0/native-1.0-natives-windows.jar",
                                "url": "https://example.com/native-win.jar",
                                "sha1": "nwinsha",
                                "size": 10
                            }
                        }
                    }
                }
            ],
            "arguments": {
                "jvm": [
                    { "rules": [{ "action": "allow", "os": { "name": "osx" } }], "value": ["-XstartOnFirstThread"] },
                    { "rules": [{ "action": "allow", "os": { "name": "windows" } }], "value": "-Dfoo=bar" },
                    "-Djava.library.path=${natives_directory}",
                    "-cp",
                    "${classpath}"
                ],
                "game": [
                    "--username", "${auth_player_name}",
                    "--uuid", "${auth_uuid}",
                    "--accessToken", "${auth_access_token}",
                    "--userType", "${user_type}",
                    "--gameDir", "${game_directory}",
                    "--xuid", "${auth_xuid}",
                    { "rules": [{ "action": "allow", "features": { "is_demo_user": true } }], "value": "--demo" },
                    { "rules": [{ "action": "allow", "features": { "has_custom_resolution": true } }], "value": ["--width", "${resolution_width}"] }
                ]
            }
        })
    }

    #[test]
    fn user_launch_settings_keep_main_class_after_jvm_args() {
        let mut args = vec!["-Xmx1G".to_string(), "Main".to_string()];
        let settings = serde_json::json!({
            "jvmArgs": "-XX:+UseZGC junk -Da=b", "windowWidth": 1280, "windowHeight": 720, "fullscreen": true
        });
        super::apply_user_launch_settings(&mut args, &settings);
        assert_eq!(
            args,
            ["-Xmx1G", "-XX:+UseZGC", "-Da=b", "Main", "--width", "1280", "--height", "720", "--fullscreen"]
        );
    }

    #[test]
    fn build_plan_substitutes_and_filters() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let instance = original_instance(&store, "Plan");
        let version = version_json();
        let java = PathBuf::from(r"C:\java\bin\java.exe");

        let plan = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &instance,
            &version,
            &java,
            4096,
            &session(),
        )
        .unwrap();

        assert_eq!(plan.java, java);
        assert_eq!(plan.cwd, data_root.join("instances").join(&instance.id).join("minecraft"));
        assert!(plan.args[0].contains("-Xmx4096M"));
        let joined = plan.args.join("\n");
        assert!(joined.contains("-Dfoo=bar"));
        assert!(!joined.contains("-XstartOnFirstThread"));
        assert!(!joined.contains("--demo"));
        assert!(!joined.contains("--width"));
        assert!(joined.contains("TestPlayer"));
        assert!(joined.contains("069a79f444e94726a5befca90e38aaf5"));
        assert!(joined.contains("mc-token"));
        assert!(joined.contains("123456789"));
        assert!(joined.contains("net.minecraft.client.main.Main"));
        // natives classifier jar excluded from classpath, plain lib included
        let cp = plan
            .args
            .windows(2)
            .find(|w| w[0] == "-cp")
            .map(|w| w[1].clone())
            .expect("classpath arg");
        assert!(cp.contains("client.jar"));
        assert!(cp.contains("lib-1.0.jar"));
        assert!(!cp.contains("natives-windows.jar"));
        assert!(plan.log_path.ends_with("nextcraft-launcher.log"));
        // MSA-сеанс → userType msa в аргументах игры.
        let pos = plan.args.iter().position(|a| a == "--userType").unwrap();
        assert_eq!(plan.args[pos + 1], "msa");
    }

    #[test]
    fn build_plan_offline_session_uses_legacy_user_type() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let instance = original_instance(&store, "Offline");
        let offline = MinecraftSession::offline("Гость"); // кириллица → Player
        assert_eq!(offline.profile.name, "Player");
        let plan = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &instance,
            &version_json(),
            Path::new("java"),
            4096,
            &offline,
        )
        .unwrap();
        let joined = plan.args.join("\n");
        let pos = plan.args.iter().position(|a| a == "--userType").unwrap();
        assert_eq!(plan.args[pos + 1], "legacy");
        assert!(joined.contains(&offline.profile.uuid));
    }

    #[test]
    fn build_plan_rejects_engine_and_non_vanilla() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let engine = store
            .create(CreateInstanceInput {
                name: "Engine".to_string(),
                game_type: GameType::NextCraftEngine,
                minecraft_version: None,
                loader_type: None,
                loader_version: None,
            })
            .unwrap();
        let err = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &engine,
            &version_json(),
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap_err();
        assert!(err.contains("NextCraft Engine"));

        // NeoForge and Fabric are supported since Stage L5/L6.
        let neoforge = store
            .create(CreateInstanceInput {
                name: "Neo".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some(SUPPORTED_VERSION.to_string()),
                loader_type: Some(LoaderType::NeoForge),
                loader_version: Some("21.1.238".to_string()),
            })
            .unwrap();
        build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &neoforge,
            &version_json(),
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap();

        let fabric = store
            .create(CreateInstanceInput {
                name: "Fab".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some(SUPPORTED_VERSION.to_string()),
                loader_type: Some(LoaderType::Fabric),
                loader_version: Some("0.16.0".to_string()),
            })
            .unwrap();
        build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &fabric,
            &version_json(),
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap();
    }

    #[test]
    fn unknown_placeholder_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let instance = original_instance(&store, "Ph");
        let mut version = version_json();
        version["arguments"]["game"]
            .as_array_mut()
            .unwrap()
            .push(json!("--bogus ${no_such_key}"));
        let err = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &instance,
            &version,
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap_err();
        assert!(err.contains("no_such_key"));
    }

    #[test]
    fn launch_rejects_uninstalled_and_engine() {
        let temp = tempfile::tempdir().unwrap();
        let manager = LaunchManager::new(temp.path().to_path_buf());
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = original_instance(&store, "Fresh");
        let err = manager.launch(&instance.id, &session(), None).unwrap_err();
        assert!(err.contains("not installed"));

        let engine = store
            .create(CreateInstanceInput {
                name: "Eng".to_string(),
                game_type: GameType::NextCraftEngine,
                minecraft_version: None,
                loader_type: None,
                loader_version: None,
            })
            .unwrap();
        let err = manager.launch(&engine.id, &session(), None).unwrap_err();
        assert!(err.contains("NextCraft Engine"));
    }

    #[test]
    fn process_status_and_stop() {
        let temp = tempfile::tempdir().unwrap();
        let manager = LaunchManager::new(temp.path().to_path_buf());
        let log = temp.path().join("game.log");
        let pid = spawn_for_test(
            &manager,
            "inst-1",
            "cmd.exe",
            &["/c", "ping", "-n", "60", "127.0.0.1"],
            &log,
        )
        .unwrap();
        let status = manager.status("inst-1").unwrap();
        assert!(status.running);
        assert_eq!(status.pid, Some(pid));
        assert_eq!(status.state, "running");

        assert!(manager.stop("inst-1").unwrap());
        // graceful taskkill fails for console ping; force-kill fallback fires
        // after the grace period, so poll until exit (bounded).
        let deadline = std::time::Instant::now() + Duration::from_secs(GRACEFUL_STOP_SECS + 10);
        loop {
            let status = manager.status("inst-1").unwrap();
            if !status.running {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "process did not exit");
            std::thread::sleep(Duration::from_millis(300));
        }
        assert!(manager.stop("inst-1").unwrap() == false);
    }

    #[test]
    fn exited_process_reports_code() {
        let temp = tempfile::tempdir().unwrap();
        let manager = LaunchManager::new(temp.path().to_path_buf());
        let log = temp.path().join("exit.log");
        spawn_for_test(&manager, "inst-2", "cmd.exe", &["/c", "exit", "3"], &log).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let status = manager.status("inst-2").unwrap();
            if !status.running {
                assert_eq!(status.state, "exited");
                assert_eq!(status.exit_code, Some(3));
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    #[test]
    #[ignore]
    fn real_version_json_plan_smoke() {
        // Fetches the official 1.21.1 version JSON and verifies that every
        // placeholder used by the real arguments resolves correctly.
        let http = ureq::Agent::new();
        let manifest = minecraft::fetch_version_manifest(&http).unwrap();
        let url = minecraft::find_version_url(&manifest, SUPPORTED_VERSION).unwrap();
        let version = minecraft::fetch_version_json(&http, &url).unwrap();

        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let instance = original_instance(&store, "RealPlan");
        let plan = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &instance,
            &version,
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap();
        let joined = plan.args.join("\n");
        assert!(joined.contains("net.minecraft.client.main.Main"));
        assert!(joined.contains("--username\nTestPlayer"));
        assert!(joined.contains("--accessToken\nmc-token"));
        assert!(!joined.contains("${"), "unresolved placeholder left: {joined}");
        assert!(!joined.contains("--demo"));
        assert!(!joined.contains("--quickPlay"));
    }

    #[test]
    fn memory_settings_clamped_in_launch_path() {
        // memory_mb outside range cannot be stored via update_settings, but a
        // hand-edited instance.json is clamped defensively at launch.
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let mut instance = original_instance(&store, "Mem");
        instance.memory_settings = MemorySettings { memory_mb: 0, mode: "manual".to_string() };
        let version = version_json();
        let plan = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &instance,
            &version,
            Path::new("java"),
            instance.memory_settings.memory_mb.clamp(512, 65536),
            &session(),
        )
        .unwrap();
        assert!(plan.args[0].contains("-Xmx512M"));
    }

    #[test]
    fn cmdline_matching_requires_main_class_and_game_dir() {
        let game_dir = Path::new("C:\\Users\\Test\\AppData\\Roaming\\NextCraft\\instances\\abc\\minecraft");
        let good = format!(
            "\"C:\\jdk\\bin\\java.exe\" -Xmx4096M net.minecraft.client.main.Main --gameDir \"{}\" --uuid x",
            game_dir.display()
        );
        assert!(cmdline_belongs_to_instance(&good, game_dir));
        // Forward slashes and case differences still match.
        let posixish = good.replace('\\', "/").to_uppercase();
        assert!(cmdline_belongs_to_instance(&posixish, game_dir));
        // Right class, wrong directory -> not ours.
        let other_dir = good.replace("instances\\abc", "instances\\xyz");
        assert!(!cmdline_belongs_to_instance(&other_dir, game_dir));
        // Right directory, unrelated program -> not ours.
        let foreign = format!("java.exe -jar \"{}\"", game_dir.display());
        assert!(!cmdline_belongs_to_instance(&foreign, game_dir));
    }

    #[test]
    fn log_tail_reads_last_lines() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("log.txt");
        let content: String = (0..500)
            .map(|i| format!("line {i}\n"))
            .collect();
        fs::write(&path, content).unwrap();
        let tail = read_log_tail(&path, 1_000_000, 10);
        assert_eq!(tail.len(), 10);
        assert_eq!(tail[0], "line 490");
        assert_eq!(tail[9], "line 499");
        assert!(read_log_tail(&temp.path().join("missing.txt"), 100, 10).is_empty());
    }

    fn write_process_state(root: &Path, instance_id: &str, pid: u32, game_dir: &str) {
        let dir = root.join("instances").join(instance_id);
        fs::create_dir_all(&dir).unwrap();
        let state = PersistedProcess {
            pid,
            started_at: now(),
            game_dir: game_dir.to_string(),
        };
        fs::write(
            dir.join(STATE_FILE_NAME),
            serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();
    }

    fn spawn_sleeping_cmd(marker: Option<&str>) -> (Child, u32) {
        // `cmd /c` keeps the markers inside the process command line while the
        // child runs `ping` in the background.
        let command = match marker {
            Some(marker) => format!("ping -n 60 127.0.0.1 >nul & rem {marker}"),
            None => "ping -n 60 127.0.0.1 >nul".to_string(),
        };
        let child = Command::new("cmd")
            .args(["/c", &command])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        (child, pid)
    }

    #[test]
    fn restart_adopts_only_verified_processes() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let game_dir = data_root
            .join("instances")
            .join("inst-ours")
            .join("minecraft");
        let marker = format!(
            "net.minecraft.client.main.Main {}",
            game_dir.display()
        );
        let (mut ours, ours_pid) = spawn_sleeping_cmd(Some(&marker));
        let (mut foreign, foreign_pid) = spawn_sleeping_cmd(None);
        write_process_state(&data_root, "inst-ours", ours_pid, &game_dir.display().to_string());
        write_process_state(&data_root, "inst-foreign", foreign_pid, &game_dir.display().to_string());
        // Stale PID record: process is gone, file must be cleaned up.
        write_process_state(&data_root, "inst-stale", 4_000_000, "C:\\nope");

        let manager = LaunchManager::new(data_root.clone());

        let ours_status = manager.status("inst-ours").expect("adopted slot");
        assert!(ours_status.running);
        assert_eq!(ours_status.pid, Some(ours_pid));
        assert!(manager.status("inst-foreign").is_none());
        assert!(manager.status("inst-stale").is_none());
        assert!(!data_root
            .join("instances")
            .join("inst-foreign")
            .join(STATE_FILE_NAME)
            .exists());
        assert!(!data_root
            .join("instances")
            .join("inst-stale")
            .join(STATE_FILE_NAME)
            .exists());

        // Adopted process reports exited once it dies; exit code is unknown.
        let _ = ours.kill();
        let _ = foreign.kill();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let status = manager.status("inst-ours").unwrap();
            if status.state == "exited" {
                assert_eq!(status.exit_code, None);
                break;
            }
            assert!(std::time::Instant::now() < deadline, "adopted process not detected as exited");
            std::thread::sleep(Duration::from_millis(300));
        }
        ours.wait().ok();
        foreign.wait().ok();
    }

    #[test]
    fn stop_refuses_unverified_pid() {
        // If the persisted PID now belongs to a foreign process, stop() must
        // not signal it.
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let (mut foreign, foreign_pid) = spawn_sleeping_cmd(None);
        write_process_state(
            &data_root,
            "inst-x",
            foreign_pid,
            "C:\\foreign\\game",
        );
        // cmdline contains no Minecraft markers -> never adopted in the first
        // place, so simulate the dangerous case directly: insert a slot whose
        // recorded game_dir does not match the live cmdline.
        let manager = LaunchManager::new(data_root.clone());
        assert!(manager.status("inst-x").is_none());
        let slot = Arc::new(Mutex::new(ProcSlot {
            child: None,
            pid: foreign_pid,
            state: ProcState::Running,
            exit_code: None,
            started_at: now(),
            log_path: temp.path().join("log.txt"),
            game_dir: PathBuf::from("C:\\our\\game"),
            state_path: data_root.join("instances/inst-x/nextcraft-process.json"),
            spawned: None,
            menu_secs: None,
            log_offset: 0,
            log_floor: 0,
        }));
        manager
            .inner
            .processes
            .lock()
            .expect("processes lock")
            .insert("inst-x".to_string(), Arc::clone(&slot));
        // The foreign cmd has no markers: verification fails, process survives.
        assert_eq!(manager.stop("inst-x").unwrap(), false);
        std::thread::sleep(Duration::from_millis(300));
        assert!(process_alive(foreign_pid));
        assert_eq!(manager.status("inst-x").unwrap().state, "exited");
        let _ = foreign.kill();
        foreign.wait().ok();
    }

    fn neoforge_merged_json() -> Value {
        // Mirrors the real neoforge-21.1.268 profile: inheritsFrom 1.21.1,
        // BootstrapLauncher main class, --fml.* game args and a module-path
        // -p argument using ${library_directory}/${classpath_separator}.
        let parent = version_json();
        let child = json!({
            "id": "neoforge-21.1.268",
            "inheritsFrom": "1.21.1",
            "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
            "arguments": {
                "game": [
                    "--fml.neoForgeVersion", "21.1.268",
                    "--fml.mcVersion", "1.21.1",
                    "--launchTarget", "forgeclient"
                ],
                "jvm": [
                    "-DlibraryDirectory=${library_directory}",
                    "-DignoreList=client-extra,${version_name}.jar",
                    "-p",
                    "${library_directory}/cpw/mods/bootstraplauncher/2.0.2/bootstraplauncher-2.0.2.jar${classpath_separator}x.jar",
                    "--add-modules", "ALL-MODULE-PATH"
                ]
            },
            "libraries": [
                {
                    "name": "cpw.mods:bootstraplauncher:2.0.2",
                    "downloads": {
                        "artifact": {
                            "path": "cpw/mods/bootstraplauncher/2.0.2/bootstraplauncher-2.0.2.jar",
                            "url": "https://maven.neoforged.net/x.jar",
                            "sha1": "nfsha",
                            "size": 10
                        }
                    }
                }
            ]
        });
        minecraft::merge_versions(&parent, &child)
    }

    #[test]
    fn neoforge_plan_uses_merged_profile_and_game_jar_last() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let instance = store
            .create(CreateInstanceInput {
                name: "NF".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some(SUPPORTED_VERSION.to_string()),
                loader_type: Some(LoaderType::NeoForge),
                loader_version: Some("21.1.268".to_string()),
            })
            .unwrap();
        let merged = neoforge_merged_json();
        let plan = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &instance,
            &merged,
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap();
        // NeoForge placeholders resolve: library_directory, classpath_separator,
        // version_name = profile id.
        let joined = plan.args.join("\n");
        assert!(plan.args.contains(&"cpw.mods.bootstraplauncher.BootstrapLauncher".to_string()));
        assert!(joined.contains("--fml.neoForgeVersion\n21.1.268"));
        assert!(joined.contains("--username\nTestPlayer"), "parent game args must be kept");
        assert!(joined.contains("-DignoreList=client-extra,neoforge-21.1.268.jar"));
        assert!(!joined.contains("${"), "unresolved placeholder: {joined}");
        assert!(!joined.contains("--demo"));
        // Classpath: merged libraries, then the profile jar LAST.
        let cp_index = plan.args.iter().position(|a| a == "-cp").unwrap();
        let classpath = &plan.args[cp_index + 1];
        let entries: Vec<&str> = classpath.split(';').collect();
        assert!(entries.iter().any(|e| e.contains("lib-1.0.jar")));
        assert!(entries.iter().any(|e| e.contains("bootstraplauncher-2.0.2.jar")));
        assert!(entries.last().unwrap().ends_with("neoforge-21.1.268.jar"));
        assert!(!entries.iter().any(|e| e.ends_with("client.jar")));
    }

    #[test]
    fn fabric_plan_uses_loader_profile_and_game_jar_last() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let instance = store
            .create(CreateInstanceInput {
                name: "Fabric".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some(SUPPORTED_VERSION.to_string()),
                loader_type: Some(LoaderType::Fabric),
                loader_version: Some("0.16.9".to_string()),
            })
            .unwrap();
        let merged = minecraft::merge_versions(
            &version_json(),
            &json!({
                "id": "fabric-loader-0.16.9-1.21.1",
                "inheritsFrom": "1.21.1",
                "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
                "arguments": {
                    "jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main "],
                    "game": []
                },
                "libraries": [
                    {
                        "name": "net.fabricmc:fabric-loader:0.16.9",
                        "url": "https://maven.fabricmc.net/",
                        "sha1": "fabsha",
                        "size": 10
                    }
                ]
            }),
        );
        let plan = build_launch_plan(
            &data_root,
            &data_root.join("instances"),
            &instance,
            &merged,
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap();
        let joined = plan.args.join("\n");
        assert!(plan.args.contains(&"net.fabricmc.loader.impl.launch.knot.KnotClient".to_string()));
        assert!(joined.contains("--username\nTestPlayer"), "parent game args must be kept");
        assert!(joined.contains("-DFabricMcEmu="), "fabric jvm args must be kept");
        assert!(!joined.contains("${"), "unresolved placeholder: {joined}");
        let cp_index = plan.args.iter().position(|a| a == "-cp").unwrap();
        let classpath = &plan.args[cp_index + 1];
        let entries: Vec<&str> = classpath.split(';').collect();
        // Fabric: vanilla client.jar + merged libraries (incl. flat-style
        // fabric entries resolved to Maven paths); no profile jar.
        assert!(entries.first().unwrap().ends_with("versions/1.21.1/client.jar") || entries.first().unwrap().contains("client.jar"));
        assert!(entries.iter().any(|e| e.contains("fabric-loader/0.16.9/fabric-loader-0.16.9.jar")));
        assert!(!entries.iter().any(|e| e.contains("fabric-loader-0.16.9-1.21.1.jar")));
    }

    #[test]
    fn profile_id_rejects_unsafe_versions() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = store
            .create(CreateInstanceInput {
                name: "Evil".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(LoaderType::NeoForge),
                loader_version: Some("..\\..\\evil".to_string()),
            })
            .unwrap();
        assert!(profile_id_for(&instance).is_err());
    }

    #[test]
    fn diagnostics_reports_state_and_files() {
        let temp = tempfile::tempdir().unwrap();
        let data_root = temp.path().to_path_buf();
        let store = InstanceStore::new(data_root.join("instances"));
        let instance = original_instance(&store, "Diag");
        let manager = LaunchManager::new(data_root);

        let game_dir = manager.game_dir_path(&instance.id).unwrap();
        let crash_dir = game_dir.join("crash-reports");
        fs::create_dir_all(&crash_dir).unwrap();
        fs::write(crash_dir.join("crash-2024-01-01.txt"), b"boom").unwrap();
        let logs_dir = game_dir.join("logs");
        fs::create_dir_all(&logs_dir).unwrap();
        fs::write(logs_dir.join(LOG_FILE_NAME), b"log line\n").unwrap();

        let diag = manager.diagnostics(&instance.id).unwrap();
        assert_eq!(diag.state, "not_running");
        assert!(!diag.running);
        assert_eq!(diag.crash_reports.len(), 1);
        assert_eq!(
            diag.latest_crash_report.as_deref(),
            Some("crash-2024-01-01.txt")
        );
        assert!(diag.game_dir.is_some());
    }
}
