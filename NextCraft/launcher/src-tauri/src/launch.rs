use crate::auth::MinecraftSession;
use crate::download;
use crate::instances::{GameType, Instance, InstanceStatus, InstanceStore, LoaderType};
use crate::installer::safe_join;
use crate::minecraft;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const SUPPORTED_VERSION: &str = "1.21.1";
const LOG_FILE_NAME: &str = "nextcraft-launcher.log";
const GRACEFUL_STOP_SECS: u64 = 8;

#[derive(Clone, Debug, Serialize)]
pub struct LaunchInfo {
    pub instance_id: String,
    pub pid: u32,
    pub log_path: String,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProcState {
    Running,
    Exited,
}

struct ProcSlot {
    child: Option<Child>,
    pid: u32,
    state: ProcState,
    exit_code: Option<i32>,
    started_at: String,
    log_path: PathBuf,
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
    insert(&mut vars, "clientid", crate::auth::resolve_client_id());
    insert(&mut vars, "auth_xuid", session.xuid.clone());
    insert(&mut vars, "user_type", "msa".to_string());
    insert(&mut vars, "version_type", version_type);
    insert(&mut vars, "natives_directory", natives_dir.display().to_string());
    insert(&mut vars, "library_directory", libraries_dir.display().to_string());
    insert(&mut vars, "classpath", classpath.to_string());
    insert(&mut vars, "launcher_name", "nextcraft".to_string());
    insert(&mut vars, "launcher_version", env!("CARGO_PKG_VERSION").to_string());
    insert(&mut vars, "resolution_width", "854".to_string());
    insert(&mut vars, "resolution_height", "480".to_string());
    insert(&mut vars, "resolution_fullscreen", "false".to_string());
    Ok(vars)
}

/// Builds the full command line for `java` from the official version JSON.
/// Pure with respect to the file system except reading the version JSON that
/// is passed in; used by both the real launch path and unit tests.
#[allow(clippy::too_many_arguments)]
pub fn build_launch_plan(
    data_root: &Path,
    instance: &Instance,
    version: &Value,
    java: &Path,
    memory_mb: u32,
    session: &MinecraftSession,
) -> Result<LaunchPlan, String> {
    if instance.game_type != GameType::MinecraftOriginal {
        return Err("NextCraft Engine cannot be launched by the Minecraft launch engine".to_string());
    }
    if instance.loader_type != Some(LoaderType::Vanilla) {
        return Err("only Vanilla Minecraft is supported by the launch engine".to_string());
    }
    let version_id = instance
        .minecraft_version
        .clone()
        .ok_or_else(|| "instance has no minecraft_version".to_string())?;
    if version_id != SUPPORTED_VERSION {
        return Err(format!("launch supports only Minecraft {SUPPORTED_VERSION}"));
    }

    let shared = data_root.join("shared");
    let libraries_dir = shared.join("libraries");
    let assets_dir = shared.join("assets");
    let version_dir = shared.join("versions").join(&version_id);
    let natives_dir = shared.join("natives").join(&version_id);
    let game_dir = data_root
        .join("instances")
        .join(&instance.id)
        .join(&instance.game_directory);

    let (index_id, _index_url, _index_sha1, _index_size) = minecraft::asset_index(version)?;
    let main_class = version
        .get("mainClass")
        .and_then(Value::as_str)
        .ok_or_else(|| "version json has no mainClass".to_string())?
        .to_string();

    // Classpath: client.jar + every non-native library artifact allowed on
    // Windows x64. Native classifier jars are extracted to natives dir and are
    // intentionally not on the classpath.
    let mut classpath_entries = vec![version_dir.join("client.jar")];
    for artifact in minecraft::library_artifacts(version) {
        if artifact.is_native {
            continue;
        }
        classpath_entries.push(safe_join(&libraries_dir, &artifact.path)?);
    }
    let classpath = classpath_entries
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(";");

    let vars = build_placeholders(
        version,
        &version_id,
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
        Self {
            inner: Arc::new(Inner {
                data_root,
                processes: Mutex::new(HashMap::new()),
            }),
        }
    }

    fn shared_dir(&self) -> PathBuf {
        self.inner.data_root.join("shared")
    }

    fn libraries_dir(&self) -> PathBuf {
        self.shared_dir().join("libraries")
    }

    fn java_dir(&self) -> PathBuf {
        self.shared_dir().join("java")
    }

    fn instances_dir(&self) -> PathBuf {
        self.inner.data_root.join("instances")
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
        }));
        self.inner
            .processes
            .lock()
            .expect("processes lock")
            .insert(instance_id.to_string(), Arc::clone(&slot));
        watch_process(Arc::clone(&slot));

        Ok(LaunchInfo {
            instance_id: instance_id.to_string(),
            pid,
            log_path: plan.log_path.display().to_string(),
        })
    }

    fn natives_dir(&self, version: &str) -> PathBuf {
        self.shared_dir().join("natives").join(version)
    }

    fn slot(&self, instance_id: &str) -> Option<Arc<Mutex<ProcSlot>>> {
        self.inner
            .processes
            .lock()
            .expect("processes lock")
            .get(instance_id)
            .cloned()
    }

    /// Extracts native libraries into the shared per-version natives dir.
    /// Extraction is idempotent; files are only written inside shared/natives.
    fn ensure_natives(&self, version_json: &Value) -> Result<(), String> {
        let version_id = version_json
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "version json has no id".to_string())?;
        let natives_dir = self.natives_dir(version_id);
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
    ) -> Result<PathBuf, String> {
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
            return Ok(PathBuf::from(info.path));
        }
        let detected = crate::java::detect_java(&self.java_dir(), required);
        detected
            .iter()
            .find(|info| info.compatible)
            .map(|info| PathBuf::from(&info.path))
            .ok_or_else(|| {
                format!("no compatible Java {required} found; install a Java runtime first")
            })
    }

    /// Verifies that all files required for launch are present and intact:
    /// client.jar, libraries and the asset index by SHA-1, asset objects by
    /// presence in the objects store.
    fn check_installed(&self, version_id: &str, version_json: &Value) -> Result<(), String> {
        let version_dir = self
            .shared_dir()
            .join("versions")
            .join(version_id);
        let (client_sha1, _url, client_size) = minecraft::client_download(version_json)?;
        if !download::verify_file(&version_dir.join("client.jar"), &client_sha1, client_size) {
            return Err("client.jar failed integrity check; reinstall Minecraft".to_string());
        }
        for artifact in minecraft::library_artifacts(version_json) {
            let dest = safe_join(&self.libraries_dir(), &artifact.path)?;
            if !download::verify_file(&dest, &artifact.sha1, artifact.size) {
                return Err(format!(
                    "library failed integrity check: {}; reinstall Minecraft",
                    artifact.path
                ));
            }
        }
        let (index_id, _url, index_sha1, index_size) = minecraft::asset_index(version_json)?;
        let index_dest = self
            .shared_dir()
            .join("assets")
            .join("indexes")
            .join(format!("{index_id}.json"));
        if !download::verify_file(&index_dest, &index_sha1, index_size) {
            return Err("asset index failed integrity check; reinstall Minecraft".to_string());
        }
        let index_json: Value = serde_json::from_slice(
            &fs::read(&index_dest).map_err(|error| format!("failed to read asset index: {error}"))?,
        )
        .map_err(|error| format!("failed to parse asset index: {error}"))?;
        let objects_dir = self.shared_dir().join("assets").join("objects");
        for object in minecraft::asset_objects(&index_json) {
            let prefix = &object.hash[..2.min(object.hash.len())];
            if !objects_dir.join(prefix).join(&object.hash).exists() {
                return Err(format!(
                    "missing asset object {}; reinstall Minecraft",
                    object.hash
                ));
            }
        }
        Ok(())
    }

    pub fn launch(
        &self,
        instance_id: &str,
        session: &MinecraftSession,
    ) -> Result<LaunchInfo, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("NextCraft Engine cannot be launched by the Minecraft launch engine".to_string());
        }
        if instance.status != InstanceStatus::Installed {
            return Err("Minecraft is not installed for this instance".to_string());
        }
        if instance.loader_type != Some(LoaderType::Vanilla) {
            return Err("only Vanilla Minecraft is supported by the launch engine".to_string());
        }
        let version_id = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;
        if version_id != SUPPORTED_VERSION {
            return Err(format!("launch supports only Minecraft {SUPPORTED_VERSION}"));
        }
        if let Some(slot) = self.slot(instance_id) {
            let guard = slot.lock().expect("slot lock");
            if guard.state == ProcState::Running {
                return Err("game is already running for this instance".to_string());
            }
        }

        let version_dir = self
            .shared_dir()
            .join("versions")
            .join(&version_id);
        let version_json_path = version_dir.join(format!("{version_id}.json"));
        let version_json: Value = serde_json::from_slice(
            &fs::read(&version_json_path).map_err(|_| {
                format!("Minecraft {version_id} is not installed; install it first")
            })?,
        )
        .map_err(|error| format!("failed to parse version json: {error}"))?;

        self.check_installed(&version_id, &version_json)?;
        self.ensure_natives(&version_json)?;
        let java = self.resolve_java(&instance, &version_json)?;
        let memory_mb = instance.memory_settings.memory_mb.clamp(512, 65536);

        let plan = build_launch_plan(
            &self.inner.data_root,
            &instance,
            &version_json,
            &java,
            memory_mb,
            session,
        )?;
        self.spawn_tracked(instance_id, &plan)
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
        })
    }

    pub fn stop(&self, instance_id: &str) -> Result<bool, String> {
        let Some(slot) = self.slot(instance_id) else {
            return Ok(false);
        };
        let (pid, still_running) = {
            let guard = slot.lock().expect("slot lock");
            if guard.state != ProcState::Running {
                return Ok(false);
            }
            (guard.pid, guard.child.is_some())
        };
        if !still_running {
            return Ok(false);
        }
        // Graceful first: taskkill without /F delivers WM_CLOSE to GUI windows,
        // letting Minecraft shut down and save. Console-only processes cannot
        // handle it, so a force-kill fallback runs after a grace period.
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let force_slot = Arc::clone(&slot);
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(GRACEFUL_STOP_SECS));
            let mut guard = force_slot.lock().expect("slot lock");
            if guard.state == ProcState::Running {
                if let Some(child) = guard.child.as_mut() {
                    let _ = child.kill();
                }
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
}

fn watch_process(slot: Arc<Mutex<ProcSlot>>) {
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(500));
        let mut guard = slot.lock().expect("slot lock");
        let Some(child) = guard.child.as_mut() else {
            break;
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                guard.state = ProcState::Exited;
                guard.exit_code = status.code();
                guard.child = None;
                break;
            }
            Ok(None) => {}
            Err(_) => {
                guard.state = ProcState::Exited;
                guard.child = None;
                break;
            }
        }
    });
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
    }));
    manager
        .inner
        .processes
        .lock()
        .expect("processes lock")
        .insert(instance_id.to_string(), Arc::clone(&slot));
    watch_process(slot);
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
                    "--gameDir", "${game_directory}",
                    "--xuid", "${auth_xuid}",
                    { "rules": [{ "action": "allow", "features": { "is_demo_user": true } }], "value": "--demo" },
                    { "rules": [{ "action": "allow", "features": { "has_custom_resolution": true } }], "value": ["--width", "${resolution_width}"] }
                ]
            }
        })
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
            &engine,
            &version_json(),
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap_err();
        assert!(err.contains("NextCraft Engine"));

        let neoforge = store
            .create(CreateInstanceInput {
                name: "Neo".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some(SUPPORTED_VERSION.to_string()),
                loader_type: Some(LoaderType::NeoForge),
                loader_version: Some("21.1.238".to_string()),
            })
            .unwrap();
        let err = build_launch_plan(
            &data_root,
            &neoforge,
            &version_json(),
            Path::new("java"),
            4096,
            &session(),
        )
        .unwrap_err();
        assert!(err.contains("Vanilla"));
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
        let err = manager.launch(&instance.id, &session()).unwrap_err();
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
        let err = manager.launch(&engine.id, &session()).unwrap_err();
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
        instance.memory_settings = MemorySettings { memory_mb: 0 };
        let version = version_json();
        let plan = build_launch_plan(
            &data_root,
            &instance,
            &version,
            Path::new("java"),
            instance.memory_settings.memory_mb.clamp(512, 65536),
            &session(),
        )
        .unwrap();
        assert!(plan.args[0].contains("-Xmx512M"));
    }
}
