use crate::download;
use crate::fabric;
use crate::instances::{GameType, InstanceStatus, InstanceStore, LoaderType};
use crate::minecraft;
use crate::neoforge;
use serde::Serialize;
use serde_json::Value;
use ureq::Agent;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use uuid::Uuid;
use walkdir::WalkDir;

const SUPPORTED_VERSION: &str = "1.21.1";
const JAVA_RUNTIME_URL: &str =
    "https://api.adoptium.net/v3/binary/latest/21/ga/windows/x64/jre/hotspot/normal/eclipse";

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Running,
    Done,
    Error,
    Cancelled,
}

#[derive(Clone, Debug, Serialize)]
pub struct InstallState {
    pub job_id: String,
    pub instance_id: String,
    pub version: String,
    pub stage: String,
    pub current: String,
    pub done: usize,
    pub total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub percent: f64,
    pub status: JobStatus,
    pub error: Option<String>,
    pub result: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

impl InstallState {
    fn new(job_id: &str, instance_id: &str, version: &str) -> Self {
        Self {
            job_id: job_id.to_string(),
            instance_id: instance_id.to_string(),
            version: version.to_string(),
            stage: "queued".to_string(),
            current: String::new(),
            done: 0,
            total: 0,
            bytes_done: 0,
            bytes_total: 0,
            percent: 0.0,
            status: JobStatus::Running,
            error: None,
            result: None,
            started_at: chrono::Utc::now().to_rfc3339(),
            finished_at: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct VerifyReport {
    pub version: String,
    pub checked: usize,
    pub missing: usize,
    pub corrupt: usize,
    pub ok: bool,
}

struct Inner {
    data_root: PathBuf,
    jobs: Mutex<HashMap<String, Arc<Mutex<InstallState>>>>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    instance_jobs: Mutex<HashMap<String, String>>,
    active_instances: Mutex<HashSet<String>>,
    active_versions: Mutex<HashSet<String>>,
}

#[derive(Clone)]
pub struct InstallManager {
    inner: Arc<Inner>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn build_agent(read_timeout_secs: u64) -> Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(30))
        .timeout_read(std::time::Duration::from_secs(read_timeout_secs))
        .build()
}

/// Deletes the old jar of a mod that was just installed under another name.
fn remove_replaced(
    mods_dir: &Path,
    present: &HashMap<String, crate::extras::InstalledProject>,
    installed: &[(String, crate::modrinth::ModrinthVersion, String)],
) {
    for (file_name, _, project_id) in installed {
        if let Some(old) = present.get(project_id).filter(|p| &p.file_name != file_name) {
            let _ = fs::remove_file(mods_dir.join(&old.file_name));
        }
    }
}

pub(crate) fn safe_join(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let path = Path::new(rel);
    if path.is_absolute()
        || !path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(format!("unsafe relative path: {rel}"));
    }
    Ok(base.join(path))
}

fn find_java_exe(dir: &Path) -> Option<PathBuf> {
    for entry in WalkDir::new(dir).max_depth(4).into_iter().flatten() {
        let path = entry.path();
        if path.file_name().and_then(|name| name.to_str()) == Some("java.exe")
            && path
                .parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str())
                == Some("bin")
        {
            return Some(path.to_path_buf());
        }
    }
    None
}

impl InstallManager {
    pub fn new(data_root: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                data_root,
                jobs: Mutex::new(HashMap::new()),
                cancels: Mutex::new(HashMap::new()),
                instance_jobs: Mutex::new(HashMap::new()),
                active_instances: Mutex::new(HashSet::new()),
                active_versions: Mutex::new(HashSet::new()),
            }),
        }
    }

    fn mc_root(&self) -> PathBuf {
        self.inner.data_root.clone()
    }

    fn versions_dir(&self, version: &str) -> PathBuf {
        self.mc_root().join("versions").join(version)
    }

    fn libraries_dir(&self) -> PathBuf {
        self.mc_root().join("libraries")
    }

    fn assets_dir(&self) -> PathBuf {
        self.mc_root().join("assets")
    }

    fn assets_objects_dir(&self) -> PathBuf {
        self.assets_dir().join("objects")
    }

    fn asset_indexes_dir(&self) -> PathBuf {
        self.assets_dir().join("indexes")
    }

    fn natives_dir(&self, version: &str) -> PathBuf {
        self.mc_root().join("natives").join(version)
    }

    fn java_dir(&self) -> PathBuf {
        self.mc_root().join("java")
    }

    /// Root of the active user's private data (falls back to shared root
    /// before a user is selected).
    fn user_root(&self) -> PathBuf {
        crate::users::active_user_root().unwrap_or_else(|_| self.inner.data_root.clone())
    }

    fn instances_dir(&self) -> PathBuf {
        self.user_root().join("instances")
    }

    fn update_state(&self, job_id: &str, update: impl FnOnce(&mut InstallState)) {
        let jobs = self.inner.jobs.lock().expect("jobs lock");
        if let Some(state) = jobs.get(job_id) {
            let mut state = state.lock().expect("state lock");
            update(&mut state);
        }
    }

    fn state(&self, job_id: &str) -> Option<InstallState> {
        let jobs = self.inner.jobs.lock().expect("jobs lock");
        jobs.get(job_id).map(|state| state.lock().expect("state lock").clone())
    }

    fn cancel_flag(&self, job_id: &str) -> Option<Arc<AtomicBool>> {
        self.inner
            .cancels
            .lock()
            .expect("cancels lock")
            .get(job_id)
            .cloned()
    }

    fn register_job(
        &self,
        job_id: &str,
        state: InstallState,
        instance_id: Option<&str>,
        version_key: &str,
    ) {
        self.inner
            .jobs
            .lock()
            .expect("jobs lock")
            .insert(job_id.to_string(), Arc::new(Mutex::new(state)));
        self.inner
            .cancels
            .lock()
            .expect("cancels lock")
            .insert(job_id.to_string(), Arc::new(AtomicBool::new(false)));
        if let Some(instance_id) = instance_id {
            self.inner
                .instance_jobs
                .lock()
                .expect("instance jobs lock")
                .insert(instance_id.to_string(), job_id.to_string());
            self.inner
                .active_instances
                .lock()
                .expect("active instances lock")
                .insert(instance_id.to_string());
        }
        self.inner
            .active_versions
            .lock()
            .expect("active versions lock")
            .insert(version_key.to_string());
    }

    fn finish_job(&self, job_id: &str, instance_id: &str, version_key: &str, result: Result<(), String>) {
        let (status, error, result_text) = match result {
            Ok(()) => (JobStatus::Done, None, self.state(job_id).and_then(|s| s.result)),
            Err(message) => {
                let status = if message == "cancelled" {
                    JobStatus::Cancelled
                } else {
                    JobStatus::Error
                };
                (status, Some(message), None)
            }
        };
        self.update_state(job_id, |state| {
            state.status = status;
            state.error = error;
            state.result = result_text;
            state.finished_at = Some(now());
            state.percent = if status == JobStatus::Done { 100.0 } else { state.percent };
        });
        if !instance_id.is_empty() {
            self.inner
                .active_instances
                .lock()
                .expect("active instances lock")
                .remove(instance_id);
        }
        self.inner
            .active_versions
            .lock()
            .expect("active versions lock")
            .remove(version_key);
    }

    /// True when the shared Minecraft and loader files of this configuration
    /// are already on disk, so nothing has to be downloaded again.
    pub fn is_ready(&self, instance: &crate::instances::Instance) -> bool {
        let Some(mc_version) = instance.minecraft_version.as_deref() else {
            return false;
        };
        let (profile_id, label, needs_jar) = match (instance.loader_type, instance.loader_version.as_deref()) {
            (Some(LoaderType::Vanilla), _) => return self.verify_installed_files(mc_version).is_ok(),
            (Some(LoaderType::NeoForge), Some(v)) => (format!("neoforge-{v}"), "NeoForge", true),
            (Some(LoaderType::Fabric), Some(v)) => (fabric::profile_id(v, mc_version), "Fabric", false),
            _ => return false,
        };
        mc_version == SUPPORTED_VERSION
            && self.verify_installed_files(mc_version).is_ok()
            && self.verify_loader_profile("", &self.mc_root(), &profile_id, label, needs_jar).is_ok()
    }

    pub fn start_minecraft_install(&self, instance_id: &str) -> Result<String, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("Minecraft install is only available for Minecraft Original".to_string());
        }
        if instance.loader_type != Some(LoaderType::Vanilla) {
            return Err("use the loader-specific install command for NeoForge/Fabric instances".to_string());
        }
        let version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;
        minecraft::validate_version_id(&version)?;

        {
            let active_instances = self.inner.active_instances.lock().expect("active instances lock");
            if active_instances.contains(instance_id) {
                return Err("install is already running for this instance".to_string());
            }
        }
        {
            let active_versions = self.inner.active_versions.lock().expect("active versions lock");
            if active_versions.contains(&version) {
                return Err(format!("install is already running for Minecraft {version}"));
            }
        }

        let job_id = Uuid::new_v4().to_string();
        let state = InstallState::new(&job_id, instance_id, &version);
        self.register_job(&job_id, state, Some(instance_id), &version);

        let manager = self.clone();
        let job = job_id.clone();
        let iid = instance_id.to_string();
        thread::spawn(move || manager.run_install(&job, &iid));
        Ok(job_id)
    }

    /// Starts a NeoForge installation for an instance whose
    /// `loader_type`/`loader_version` select NeoForge for Minecraft 1.21.1.
    /// The job first ensures the Vanilla 1.21.1 base is installed, then runs
    /// the official NeoForge installer against the shared Minecraft
    /// directory.
    pub fn start_neoforge_install(&self, instance_id: &str) -> Result<String, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("NeoForge install is only available for Minecraft Original".to_string());
        }
        if instance.loader_type != Some(LoaderType::NeoForge) {
            return Err("this instance is not configured for NeoForge".to_string());
        }
        let version = instance
            .loader_version
            .clone()
            .ok_or_else(|| "instance has no loader_version".to_string())?;
        neoforge::validate_version(&version)?;
        if instance
            .minecraft_version
            .as_deref()
            .unwrap_or("")
            != SUPPORTED_VERSION
        {
            return Err(format!(
                "NeoForge install supports only Minecraft {SUPPORTED_VERSION}"
            ));
        }

        {
            let active_instances = self.inner.active_instances.lock().expect("active instances lock");
            if active_instances.contains(instance_id) {
                return Err("install is already running for this instance".to_string());
            }
        }
        let version_key = format!("neoforge-{version}");
        {
            let active_versions = self.inner.active_versions.lock().expect("active versions lock");
            if active_versions.contains(&version_key) {
                return Err(format!("NeoForge {version} install is already running"));
            }
        }

        let job_id = Uuid::new_v4().to_string();
        let state = InstallState::new(&job_id, instance_id, &version_key);
        self.register_job(&job_id, state, Some(instance_id), &version_key);

        let manager = self.clone();
        let job = job_id.clone();
        let iid = instance_id.to_string();
        thread::spawn(move || manager.run_neoforge_install(&job, &iid, &version));
        Ok(job_id)
    }

    fn run_neoforge_install(&self, job_id: &str, instance_id: &str, version: &str) {
        let outcome = self.neoforge_install_inner(job_id, instance_id, version);
        let result = match outcome {
            Ok(()) => self
                .mark_installed(instance_id)
                .map_err(|error| format!("files installed but failed to update instance.json: {error}")),
            Err(error) => Err(error),
        };
        let version_key = self
            .state(job_id)
            .map(|state| state.version.clone())
            .unwrap_or_else(|| format!("neoforge-{version}"));
        self.finish_job(job_id, instance_id, &version_key, result);
    }

    /// Starts a Fabric Loader installation for an instance whose
    /// `loader_type`/`loader_version` select Fabric for Minecraft 1.21.1.
    /// Mirrors the NeoForge flow: verified Vanilla base first, then the
    /// official Fabric installer against the shared Minecraft directory.
    pub fn start_fabric_install(&self, instance_id: &str) -> Result<String, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("Fabric install is only available for Minecraft Original".to_string());
        }
        if instance.loader_type != Some(LoaderType::Fabric) {
            return Err("this instance is not configured for Fabric".to_string());
        }
        let version = instance
            .loader_version
            .clone()
            .ok_or_else(|| "instance has no loader_version".to_string())?;
        fabric::validate_loader_version(&version)?;
        if instance
            .minecraft_version
            .as_deref()
            .unwrap_or("")
            != SUPPORTED_VERSION
        {
            return Err(format!(
                "Fabric install supports only Minecraft {SUPPORTED_VERSION}"
            ));
        }

        {
            let active_instances = self.inner.active_instances.lock().expect("active instances lock");
            if active_instances.contains(instance_id) {
                return Err("install is already running for this instance".to_string());
            }
        }
        let version_key = fabric::profile_id(&version, SUPPORTED_VERSION);
        {
            let active_versions = self.inner.active_versions.lock().expect("active versions lock");
            if active_versions.contains(&version_key) {
                return Err(format!("Fabric {version} install is already running"));
            }
        }

        let job_id = Uuid::new_v4().to_string();
        let state = InstallState::new(&job_id, instance_id, &version_key);
        self.register_job(&job_id, state, Some(instance_id), &version_key);

        let manager = self.clone();
        let job = job_id.clone();
        let iid = instance_id.to_string();
        thread::spawn(move || manager.run_fabric_install(&job, &iid, &version));
        Ok(job_id)
    }

    fn run_fabric_install(&self, job_id: &str, instance_id: &str, loader_version: &str) {
        let outcome = self.fabric_install_inner(job_id, instance_id, loader_version);
        let result = match outcome {
            Ok(()) => self
                .mark_installed(instance_id)
                .map_err(|error| format!("files installed but failed to update instance.json: {error}")),
            Err(error) => Err(error),
        };
        let version_key = self
            .state(job_id)
            .map(|state| state.version.clone())
            .unwrap_or_else(|| fabric::profile_id(loader_version, SUPPORTED_VERSION));
        self.finish_job(job_id, instance_id, &version_key, result);
    }

    /// Finds a Java 21+ runtime for running the NeoForge installer: managed
    /// runtime first, then JAVA_HOME/PATH/system candidates.
    fn java_for_installer(&self) -> Result<PathBuf, String> {
        let detected = crate::java::detect_java(&self.java_dir(), 21);
        detected
            .iter()
            .find(|info| info.compatible)
            .map(|info| {
                if info.path == "java" {
                    PathBuf::from("java")
                } else {
                    PathBuf::from(&info.path)
                }
            })
            .ok_or_else(|| {
                "no compatible Java 21 found; install a Java runtime first".to_string()
            })
    }

    /// Ensures the Vanilla 1.21.1 base is FULLY installed (client.jar,
    /// libraries, assets — verified by checksum/existence, not just the
    /// presence of a version JSON). Returns the Minecraft root directory
    /// that doubles as the Mojang-layout game dir.
    fn prepare_mc_base(&self, job_id: &str, instance_id: &str) -> Result<PathBuf, String> {
        let mc_root = self.mc_root();
        let vanilla_ready = self.verify_installed_files(SUPPORTED_VERSION).is_ok();
        if !vanilla_ready {
            self.update_state(job_id, |state| {
                state.stage = "vanilla".to_string();
                state.current = "Installing Minecraft 1.21.1 base".to_string();
            });
            self.install_inner(job_id, instance_id)?;
        }

        // Official installers require a launcher_profiles.json marker.
        let profiles_marker = mc_root.join("launcher_profiles.json");
        if !profiles_marker.exists() {
            fs::write(&profiles_marker, br#"{"profiles":{}}"#)
                .map_err(|error| format!("failed to write {}: {error}", profiles_marker.display()))?;
        }

        // The installers expect the Mojang-layout client jar
        // `versions/<mc>/<mc>.jar`; reuse the already-verified client.jar
        // instead of downloading it again.
        let vanilla_dir = mc_root.join("versions").join(SUPPORTED_VERSION);
        let mojom_jar = vanilla_dir.join(format!("{SUPPORTED_VERSION}.jar"));
        if !mojom_jar.exists() {
            let client_jar = vanilla_dir.join("client.jar");
            if client_jar.exists() {
                fs::copy(&client_jar, &mojom_jar).map_err(|error| {
                    format!("failed to prepare {}: {error}", mojom_jar.display())
                })?;
            }
        }
        // (If client.jar is absent the installer downloads <mc>.jar itself.)
        Ok(mc_root)
    }

    /// Downloads an official loader installer jar and verifies its SHA-1
    /// against the checksum published next to it (`<url>.sha1`).
    fn download_installer_jar(
        &self,
        job_id: &str,
        client: &Agent,
        cancel: &AtomicBool,
        label: &str,
        jar_url: &str,
        sha1_url: &str,
        dest: &Path,
    ) -> Result<(), String> {
        self.update_state(job_id, |state| {
            state.stage = "installer".to_string();
            state.current = format!("Downloading {label} installer");
            state.total = 1;
            state.done = 0;
            state.bytes_total = 0;
            state.bytes_done = 0;
            state.percent = -1.0;
        });
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
        }
        let sha1_text = neoforge::fetch_text(client, sha1_url, &format!("{label} installer checksum"))?;
        let expected_sha1 = sha1_text.trim().to_string();
        if expected_sha1.len() != 40 || !expected_sha1.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("{label} maven returned an invalid installer checksum"));
        }
        download::download_to_path_no_hash(
            client,
            jar_url,
            dest,
            cancel,
            &|bytes| {
                self.update_state(job_id, |state| {
                    state.bytes_done = state.bytes_done.saturating_add(bytes);
                });
            },
        )?;
        let actual_sha1 = download::sha1_file(dest)?;
        if !actual_sha1.eq_ignore_ascii_case(&expected_sha1) {
            let _ = fs::remove_file(dest);
            return Err(format!("{label} installer checksum mismatch"));
        }
        Ok(())
    }

    /// Runs `java -jar <installer> <args>` with output captured to a log
    /// file, honoring the job cancel flag.
    fn run_installer_jar(
        &self,
        job_id: &str,
        installer_path: &Path,
        install_log: &Path,
        label: &str,
        args: &[String],
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let java = self.java_for_installer()?;
        self.update_state(job_id, |state| {
            state.stage = "installing".to_string();
            state.current = format!("Running {label} installer");
            state.percent = -1.0;
        });
        let log_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(install_log)
            .map_err(|error| format!("failed to open {}: {error}", install_log.display()))?;
        let log_err = log_file
            .try_clone()
            .map_err(|error| format!("failed to clone log handle: {error}"))?;
        let mut command = Command::new(&java);
        crate::procutil::no_window(&mut command);
        command.arg("-jar").arg(installer_path);
        for arg in args {
            command.arg(arg);
        }
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(log_err))
            .spawn()
            .map_err(|error| format!("failed to start {label} installer: {error}"))?;

        let exit_status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("cancelled".to_string());
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => thread::sleep(std::time::Duration::from_millis(500)),
                Err(error) => return Err(format!("failed to wait for installer: {error}")),
            }
        };
        if !exit_status.success() {
            let tail = fs::read_to_string(install_log)
                .unwrap_or_default()
                .lines()
                .rev()
                .take(8)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            return Err(format!(
                "{label} installer exited with {exit_status}; log: {}\n{tail}",
                install_log.display()
            ));
        }
        Ok(())
    }

    /// Post-install verification shared by loader installers: the profile
    /// JSON must exist with a mainClass and every merged library artifact
    /// must pass its checksum/size check. When `needs_game_jar` is set
    /// (NeoForge), the profile jar — a copy of the vanilla client.jar used
    /// as the last classpath entry — must also be in place. Fabric profiles
    /// contain no game jar; the vanilla client.jar is used directly.
    fn verify_loader_profile(
        &self,
        job_id: &str,
        mc_root: &Path,
        profile_id: &str,
        label: &str,
        needs_game_jar: bool,
    ) -> Result<(), String> {
        let profile_dir = mc_root.join("versions").join(profile_id);
        let profile_json_path = profile_dir.join(format!("{profile_id}.json"));
        let profile_json: Value = serde_json::from_slice(
            &fs::read(&profile_json_path).map_err(|_| {
                format!("{label} installer did not produce {}", profile_json_path.display())
            })?,
        )
        .map_err(|error| format!("failed to parse {label} profile json: {error}"))?;
        if profile_json.get("mainClass").and_then(Value::as_str).is_none() {
            return Err(format!("{label} profile json has no mainClass"));
        }

        if needs_game_jar {
            let game_jar = profile_dir.join(format!("{profile_id}.jar"));
            if !game_jar.exists() {
                // Our layout stores the client as client.jar; the Mojang-layout
                // <mc>.jar produced by the installer is an acceptable fallback.
                let vanilla_dir = mc_root.join("versions").join(SUPPORTED_VERSION);
                let client_jar = [
                    vanilla_dir.join("client.jar"),
                    vanilla_dir.join(format!("{SUPPORTED_VERSION}.jar")),
                ]
                .into_iter()
                .find(|path| path.exists())
                .ok_or_else(|| {
                    "vanilla client jar is missing; cannot create loader game jar".to_string()
                })?;
                fs::copy(&client_jar, &game_jar).map_err(|error| {
                    format!("failed to create {}: {error}", game_jar.display())
                })?;
            }
        }

        self.update_state(job_id, |state| {
            state.stage = "verify".to_string();
            state.current = format!("Verifying {label} files");
        });
        let merged = minecraft::resolve_version(&mc_root.join("versions"), profile_id)?;
        for artifact in minecraft::library_artifacts(&merged) {
            if artifact.is_native {
                continue;
            }
            let dest = safe_join(&self.libraries_dir(), &artifact.path)?;
            if !download::verify_file(&dest, &artifact.sha1, artifact.size) {
                return Err(format!(
                    "{label} library failed integrity check: {}",
                    artifact.path
                ));
            }
        }
        Ok(())
    }

    fn finish_loader_install(
        &self,
        job_id: &str,
        result_text: String,
    ) -> Result<(), String> {
        self.update_state(job_id, |state| {
            state.stage = "done".to_string();
            state.current = "Installed".to_string();
            state.percent = 100.0;
            state.result = Some(result_text);
        });
        Ok(())
    }

    fn neoforge_install_inner(
        &self,
        job_id: &str,
        instance_id: &str,
        version: &str,
    ) -> Result<(), String> {
        let client = build_agent(300);
        let cancel = self.cancel_flag(job_id).ok_or("missing cancel flag")?;
        let profile_id = format!("neoforge-{version}");
        let mc_root = self.prepare_mc_base(job_id, instance_id)?;
        let profile_dir = mc_root.join("versions").join(&profile_id);
        if self.verify_loader_profile(job_id, &mc_root, &profile_id, "NeoForge", true).is_ok() {
            return self.finish_loader_install(job_id, format!("NeoForge {version} уже скачан"));
        }

        let installer_path = profile_dir.join(format!("neoforge-{version}-installer.jar"));
        self.download_installer_jar(
            job_id,
            &client,
            &cancel,
            &format!("NeoForge {version}"),
            &neoforge::installer_jar_url(version),
            &neoforge::installer_sha1_url(version),
            &installer_path,
        )?;
        self.run_installer_jar(
            job_id,
            &installer_path,
            &profile_dir.join("install.log"),
            &format!("NeoForge {version}"),
            &[
                "--installClient".to_string(),
                mc_root.display().to_string(),
            ],
            &cancel,
        )?;
        self.verify_loader_profile(job_id, &mc_root, &profile_id, "NeoForge", true)?;
        self.finish_loader_install(
            job_id,
            format!("NeoForge {version} for Minecraft {SUPPORTED_VERSION} installed"),
        )
    }

    fn fabric_install_inner(
        &self,
        job_id: &str,
        instance_id: &str,
        loader_version: &str,
    ) -> Result<(), String> {
        let client = build_agent(300);
        let cancel = self.cancel_flag(job_id).ok_or("missing cancel flag")?;
        let profile_id = fabric::profile_id(loader_version, SUPPORTED_VERSION);
        let mc_root = self.prepare_mc_base(job_id, instance_id)?;
        let profile_dir = mc_root.join("versions").join(&profile_id);

        if self.verify_loader_profile(job_id, &mc_root, &profile_id, "Fabric", false).is_ok() {
            return self.finish_loader_install(job_id, format!("Fabric Loader {loader_version} уже скачан"));
        }

        // The Fabric installer is versioned independently of the loader;
        // always use the latest stable release from the official Maven repo.
        let installer_version = fabric::latest_installer_version(&client)?;
        let installer_path =
            profile_dir.join(format!("fabric-installer-{installer_version}.jar"));
        self.download_installer_jar(
            job_id,
            &client,
            &cancel,
            &format!("Fabric installer {installer_version}"),
            &fabric::installer_jar_url(&installer_version),
            &fabric::installer_sha1_url(&installer_version),
            &installer_path,
        )?;
        self.run_installer_jar(
            job_id,
            &installer_path,
            &profile_dir.join("install.log"),
            &format!("Fabric loader {loader_version}"),
            &[
                "client".to_string(),
                "-dir".to_string(),
                mc_root.display().to_string(),
                "-mcversion".to_string(),
                SUPPORTED_VERSION.to_string(),
                "-loader".to_string(),
                loader_version.to_string(),
            ],
            &cancel,
        )?;
        self.verify_loader_profile(job_id, &mc_root, &profile_id, "Fabric", false)?;
        self.finish_loader_install(
            job_id,
            format!(
                "Fabric Loader {loader_version} for Minecraft {SUPPORTED_VERSION} installed"
            ),
        )
    }

    pub fn start_java_install(&self) -> Result<String, String> {
        let version_key = "java-runtime".to_string();
        {
            let active_versions = self.inner.active_versions.lock().expect("active versions lock");
            if active_versions.contains(&version_key) {
                return Err("Java runtime install is already running".to_string());
            }
        }
        let job_id = Uuid::new_v4().to_string();
        let state = InstallState::new(&job_id, "", "java-21-temurin");
        self.register_job(&job_id, state, None, &version_key);
        let manager = self.clone();
        let job = job_id.clone();
        thread::spawn(move || manager.run_java_install(&job));
        Ok(job_id)
    }

    fn run_install(&self, job_id: &str, instance_id: &str) {
        let outcome = self.install_inner(job_id, instance_id);
        let result = match outcome {
            Ok(()) => self
                .mark_installed(instance_id)
                .map_err(|error| format!("files installed but failed to update instance.json: {error}")),
            Err(error) => Err(error),
        };
        let version_key = self
            .state(job_id)
            .map(|state| state.version.clone())
            .or_else(|| {
                InstanceStore::new(self.instances_dir())
                    .get(instance_id)
                    .ok()
                    .and_then(|instance| instance.minecraft_version)
            })
            .unwrap_or_default();
        self.finish_job(job_id, instance_id, &version_key, result);
    }

    fn run_java_install(&self, job_id: &str) {
        let result = self.java_install_inner(job_id);
        self.finish_job(job_id, "", "java-runtime", result);
    }

    fn mark_installed(&self, instance_id: &str) -> Result<(), String> {
        let store = InstanceStore::new(self.instances_dir());
        store.set_status(instance_id, InstanceStatus::Installed)?;
        Ok(())
    }

    fn install_inner(&self, job_id: &str, instance_id: &str) -> Result<(), String> {
        let client = build_agent(300);
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        let mc_version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;
        minecraft::validate_version_id(&mc_version)?;

        self.update_state(job_id, |state| {
            state.stage = "metadata".to_string();
            state.current = "Fetching version manifest".to_string();
        });
        let manifest = minecraft::fetch_version_manifest(&client)?;
        let version_url = minecraft::find_version_url(&manifest, &mc_version)?;
        let version_json = minecraft::fetch_version_json(&client, &version_url)?;

        let version_dir = self.versions_dir(&mc_version);
        fs::create_dir_all(&version_dir)
            .map_err(|error| format!("failed to create {}: {error}", version_dir.display()))?;
        fs::write(
            version_dir.join(format!("{mc_version}.json")),
            serde_json::to_vec_pretty(&version_json)
                .map_err(|error| format!("failed to serialize version json: {error}"))?,
        )
        .map_err(|error| format!("failed to write version json: {error}"))?;

        let (client_sha1, client_url, client_size) = minecraft::client_download(&version_json)?;
        self.update_state(job_id, |state| {
            state.stage = "client".to_string();
            state.current = "client.jar".to_string();
            state.total = 1;
            state.done = 0;
            state.bytes_total = client_size;
            state.bytes_done = 0;
        });
        let cancel = self.cancel_flag(job_id).ok_or("missing cancel flag")?;
        download::download_to_path(
            &client,
            &client_url,
            &version_dir.join("client.jar"),
            &client_sha1,
            client_size,
            &*cancel,
            &|bytes| {
                self.update_state(job_id, |state| {
                    state.bytes_done = state.bytes_done.saturating_add(bytes);
                    state.percent = if state.bytes_total > 0 {
                        (state.bytes_done as f64 / state.bytes_total as f64 * 100.0).min(100.0)
                    } else {
                        0.0
                    };
                });
            },
        )?;
        self.update_state(job_id, |state| {
            state.done = 1;
            state.percent = 100.0;
        });

        let artifacts = minecraft::library_artifacts(&version_json);
        let libraries_total_bytes: u64 = artifacts.iter().map(|artifact| artifact.size).sum();
        self.update_state(job_id, |state| {
            state.stage = "libraries".to_string();
            state.current = "libraries".to_string();
            state.total = artifacts.len();
            state.done = 0;
            state.bytes_total = libraries_total_bytes;
            state.bytes_done = 0;
            state.percent = 0.0;
        });
        let natives_dir = self.natives_dir(&mc_version);
        for (index, artifact) in artifacts.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }
            let dest = safe_join(&self.libraries_dir(), &artifact.path)?;
            self.update_state(job_id, |state| {
                state.current = artifact.name.clone();
            });
            download::download_to_path(
                &client,
                &artifact.url,
                &dest,
                &artifact.sha1,
                artifact.size,
                &*cancel,
                &|_| {},
            )?;
            if artifact.is_native {
                download::extract_native_jar(&dest, &natives_dir)?;
            }
            self.update_state(job_id, |state| {
                state.done = index + 1;
                state.bytes_done = state.bytes_done.saturating_add(artifact.size);
                state.percent = if state.total > 0 {
                    (state.done as f64 / state.total as f64 * 100.0).min(100.0)
                } else {
                    0.0
                };
            });
        }

        let (index_id, index_url, index_sha1, index_size) = minecraft::asset_index(&version_json)?;
        self.update_state(job_id, |state| {
            state.stage = "assets_index".to_string();
            state.current = "asset index".to_string();
            state.total = 1;
            state.done = 0;
            state.bytes_total = index_size;
            state.bytes_done = 0;
            state.percent = 0.0;
        });
        let index_dest = self
            .asset_indexes_dir()
            .join(format!("{index_id}.json"));
        download::download_to_path(
            &client,
            &index_url,
            &index_dest,
            &index_sha1,
            index_size,
            &*cancel,
            &|bytes| {
                self.update_state(job_id, |state| {
                    state.bytes_done = state.bytes_done.saturating_add(bytes);
                });
            },
        )?;
        let index_json: Value = serde_json::from_slice(
            &fs::read(&index_dest)
                .map_err(|error| format!("failed to read asset index: {error}"))?,
        )
        .map_err(|error| format!("failed to parse asset index: {error}"))?;
        let objects = minecraft::asset_objects(&index_json);

        self.update_state(job_id, |state| {
            state.stage = "assets".to_string();
            state.current = "assets".to_string();
            state.total = objects.len();
            state.done = 0;
            state.bytes_total = objects.iter().map(|object| object.size).sum();
            state.bytes_done = 0;
            state.percent = 0.0;
        });
        self.download_assets(job_id, objects)?;

        self.update_state(job_id, |state| {
            state.stage = "verify".to_string();
            state.current = "Verifying installed files".to_string();
        });
        self.verify_installed_files(&mc_version)?;

        self.update_state(job_id, |state| {
            state.stage = "done".to_string();
            state.current = "Installed".to_string();
            state.percent = 100.0;
            state.result = Some(format!("Minecraft {mc_version} Vanilla installed"));
        });
        Ok(())
    }

    fn download_assets(&self, job_id: &str, objects: Vec<minecraft::AssetObject>) -> Result<(), String> {
        let queue = Arc::new(Mutex::new(VecDeque::from(objects)));
        let bytes_done = Arc::new(AtomicU64::new(0));
        let first_error = Arc::new(Mutex::new(None::<String>));
        let cancel = self.cancel_flag(job_id).ok_or("missing cancel flag")?;
        let objects_dir = self.assets_objects_dir();
        let total = queue.lock().expect("queue lock").len();
        let workers = 8usize;

        let mut handles = Vec::new();
        for _ in 0..workers {
            let manager = self.clone();
            let queue = Arc::clone(&queue);
            let bytes_done = Arc::clone(&bytes_done);
            let first_error = Arc::clone(&first_error);
            let cancel = Arc::clone(&cancel);
            let objects_dir = objects_dir.clone();
            let job = job_id.to_string();
            handles.push(thread::spawn(move || {
                let client = build_agent(300);
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let object = {
                        let mut guard = queue.lock().expect("queue lock");
                        guard.pop_front()
                    };
                    let Some(object) = object else {
                        break;
                    };
                    let prefix = &object.hash[..2.min(object.hash.len())];
                    let dest = objects_dir.join(prefix).join(&object.hash);
                    let url = minecraft::asset_url(&object.hash);
                    let counter = Arc::clone(&bytes_done);
                    let on_bytes = move |bytes: u64| {
                        counter.fetch_add(bytes, Ordering::Relaxed);
                    };
                    let result = download::download_to_path(
                        &client,
                        &url,
                        &dest,
                        &object.hash,
                        object.size,
                        &*cancel,
                        &on_bytes,
                    );
                    match result {
                        Ok(skipped) => {
                            if skipped {
                                bytes_done.fetch_add(object.size, Ordering::Relaxed);
                            }
                        }
                        Err(error) => {
                            if error != "cancelled" {
                                let mut guard = first_error.lock().expect("error lock");
                                if guard.is_none() {
                                    *guard = Some(error);
                                }
                            }
                            break;
                        }
                    }
                    manager.update_state(&job, |state| {
                        state.done += 1;
                        state.bytes_done = bytes_done.load(Ordering::Relaxed);
                        state.percent = if total > 0 {
                            (state.done as f64 / total as f64 * 100.0).min(100.0)
                        } else {
                            0.0
                        };
                        state.current = format!("assets {}/{}", state.done, total);
                    });
                }
            }));
        }
        for handle in handles {
            let _ = handle.join();
        }
        if let Some(error) = first_error.lock().expect("error lock").clone() {
            return Err(error);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        Ok(())
    }

    fn verify_installed_files(&self, version: &str) -> Result<(), String> {
        let version_dir = self.versions_dir(version);
        let version_json: Value = serde_json::from_slice(
            &fs::read(version_dir.join(format!("{version}.json")))
                .map_err(|_| format!("version json for {version} is missing"))?,
        )
        .map_err(|error| format!("failed to parse version json: {error}"))?;

        let (client_sha1, _client_url, client_size) = minecraft::client_download(&version_json)?;
        if !download::verify_file(
            &version_dir.join("client.jar"),
            &client_sha1,
            client_size,
        ) {
            return Err("client.jar failed integrity check".to_string());
        }

        for artifact in minecraft::library_artifacts(&version_json) {
            let dest = safe_join(&self.libraries_dir(), &artifact.path)?;
            if !download::verify_file(&dest, &artifact.sha1, artifact.size) {
                return Err(format!("library failed integrity check: {}", artifact.path));
            }
        }

        let (index_id, _index_url, index_sha1, index_size) = minecraft::asset_index(&version_json)?;
        let index_dest = self.asset_indexes_dir().join(format!("{index_id}.json"));
        if !download::verify_file(&index_dest, &index_sha1, index_size) {
            return Err("asset index failed integrity check".to_string());
        }
        let index_json: Value = serde_json::from_slice(
            &fs::read(&index_dest).map_err(|error| format!("failed to read asset index: {error}"))?,
        )
        .map_err(|error| format!("failed to parse asset index: {error}"))?;
        for object in minecraft::asset_objects(&index_json) {
            let prefix = &object.hash[..2.min(object.hash.len())];
            let dest = self.assets_objects_dir().join(prefix).join(&object.hash);
            if !dest.exists() {
                return Err(format!("missing asset object {}", object.hash));
            }
        }
        Ok(())
    }

    fn java_install_inner(&self, job_id: &str) -> Result<(), String> {
        let java_dir = self.java_dir();
        let target = java_dir.join("temurin-21-jre");
        if let Some(java_exe) = find_java_exe(&target) {
            self.update_state(job_id, |state| {
                state.stage = "done".to_string();
                state.current = "Java 21 already installed".to_string();
                state.result = Some(java_exe.display().to_string());
            });
            return Ok(());
        }

        let client = build_agent(300);
        let cancel = self.cancel_flag(job_id).ok_or("missing cancel flag")?;
        let zip_path = java_dir.join("temurin-21-jre.zip");

        self.update_state(job_id, |state| {
            state.stage = "download".to_string();
            state.current = "Downloading Temurin JRE 21".to_string();
            state.total = 1;
            state.done = 0;
            state.bytes_total = 0;
            state.bytes_done = 0;
            state.percent = -1.0;
        });
        download::download_to_path_no_hash(
            &client,
            JAVA_RUNTIME_URL,
            &zip_path,
            &*cancel,
            &|bytes| {
                self.update_state(job_id, |state| {
                    state.bytes_done = state.bytes_done.saturating_add(bytes);
                });
            },
        )?;

        self.update_state(job_id, |state| {
            state.stage = "extract".to_string();
            state.current = "Extracting Java runtime".to_string();
            state.percent = -1.0;
        });
        let temp = java_dir.join(format!(".extract-{}", Uuid::new_v4()));
        download::extract_zip_safe(&zip_path, &temp)?;
        let java_exe = find_java_exe(&temp)
            .ok_or_else(|| "Java runtime archive does not contain bin/java.exe".to_string())?;
        if target.exists() {
            fs::remove_dir_all(&target)
                .map_err(|error| format!("failed to replace {}: {error}", target.display()))?;
        }
        fs::rename(&temp, &target).map_err(|error| {
            format!("failed to move {} -> {}: {error}", temp.display(), target.display())
        })?;
        let _ = fs::remove_file(&zip_path);

        self.update_state(job_id, |state| {
            state.stage = "done".to_string();
            state.current = "Java 21 installed".to_string();
            state.percent = 100.0;
            state.result = Some(java_exe.display().to_string());
        });
        Ok(())
    }

    pub fn status(&self, job_id: &str) -> Option<InstallState> {
        self.state(job_id)
    }

    pub fn status_for_instance(&self, instance_id: &str) -> Option<InstallState> {
        let job_id = self
            .inner
            .instance_jobs
            .lock()
            .expect("instance jobs lock")
            .get(instance_id)
            .cloned()?;
        self.state(&job_id)
    }

    pub fn cancel(&self, job_id: &str) -> bool {
        if let Some(flag) = self.cancel_flag(job_id) {
            flag.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    /// Cheap marker check: did this instance's launch files already pass a
    /// full integrity verification, and does the marker still match the
    /// installed client hash? Parses only the version JSON — launch_game uses
    /// this to skip the heavyweight report on every start.
    pub fn is_verified(&self, instance_id: &str) -> bool {
        let store = InstanceStore::new(self.instances_dir());
        let Ok(instance) = store.get(instance_id) else {
            return false;
        };
        if instance.game_type != GameType::MinecraftOriginal {
            return false;
        }
        let Some(version) = instance.minecraft_version.clone() else {
            return false;
        };
        let version_dir = self.versions_dir(&version);
        let Ok(version_json) = serde_json::from_slice::<Value>(
            &fs::read(version_dir.join(format!("{version}.json"))).unwrap_or_default(),
        ) else {
            return false;
        };
        let Ok((client_sha1, _, _)) = minecraft::client_download(&version_json) else {
            return false;
        };
        let loader_profile_id = match instance.loader_type {
            Some(LoaderType::NeoForge) => instance
                .loader_version
                .clone()
                .map(|v| format!("neoforge-{v}")),
            Some(LoaderType::Fabric) => instance
                .loader_version
                .clone()
                .map(|v| fabric::profile_id(&v, SUPPORTED_VERSION)),
            _ => None,
        };
        let marker_id = loader_profile_id.unwrap_or(version);
        fs::read_to_string(version_dir.join(format!("nc-verify-{marker_id}")))
            .map(|text| text.trim() == client_sha1)
            .unwrap_or(false)
    }

    pub fn verify_instance(&self, instance_id: &str) -> Result<VerifyReport, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("verify is only available for Minecraft Original".to_string());
        }
        let version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;
        let version_dir = self.versions_dir(&version);
        let version_json_path = version_dir.join(format!("{version}.json"));
        if !version_json_path.exists() {
            return Err("Minecraft files are not installed".to_string());
        }
        let version_json: Value = serde_json::from_slice(
            &fs::read(&version_json_path)
                .map_err(|error| format!("failed to read version json: {error}"))?,
        )
        .map_err(|error| format!("failed to parse version json: {error}"))?;

        // For loader profiles the effective library set comes from the merged
        // inheritance chain (e.g. neoforge-<v> or fabric-loader-<mc>-<v> over
        // 1.21.1).
        let loader_profile_id = match instance.loader_type {
            Some(LoaderType::NeoForge) => {
                let loader_version = instance
                    .loader_version
                    .clone()
                    .ok_or_else(|| "instance has no loader_version".to_string())?;
                neoforge::validate_version(&loader_version)?;
                Some(format!("neoforge-{loader_version}"))
            }
            Some(LoaderType::Fabric) => {
                let loader_version = instance
                    .loader_version
                    .clone()
                    .ok_or_else(|| "instance has no loader_version".to_string())?;
                fabric::validate_loader_version(&loader_version)?;
                Some(fabric::profile_id(&loader_version, SUPPORTED_VERSION))
            }
            _ => None,
        };
        let mut profile_json = version_json.clone();
        let mut profile_dir = version_dir.clone();
        if let Some(profile_id) = &loader_profile_id {
            profile_dir = self.versions_dir(profile_id);
            profile_json = minecraft::resolve_version(&self.mc_root().join("versions"), profile_id)
                .map_err(|error| format!("loader profile is not installed: {error}"))?;
        }

        let (client_sha1, _url, client_size) = minecraft::client_download(&version_json)?;
        let verified_marker = version_dir.join(format!(
            "nc-verify-{}",
            loader_profile_id.clone().unwrap_or_else(|| version.clone())
        ));
        let verified = fs::read_to_string(&verified_marker)
            .map(|text| text.trim() == client_sha1)
            .unwrap_or(false);

        let mut checked = 0usize;
        let mut missing = 0usize;
        let mut corrupt = 0usize;
        let mut check = |path: &Path, sha1: &str, size: u64| {
            checked += 1;
            let intact = fs::metadata(path)
                .map(|meta| {
                    meta.is_file()
                        && if verified {
                            meta.len() == size
                        } else {
                            download::verify_file(path, sha1, size)
                        }
                })
                .unwrap_or(false);
            if !path.exists() {
                missing += 1;
            } else if !intact {
                corrupt += 1;
            }
        };

        check(&version_dir.join("client.jar"), &client_sha1, client_size);

        // Only NeoForge produces a profile game jar; Fabric launches with
        // the vanilla client.jar directly.
        if instance.loader_type == Some(LoaderType::NeoForge) {
            if let Some(profile_id) = &loader_profile_id {
                check(
                    &profile_dir.join(format!("{profile_id}.jar")),
                    &client_sha1,
                    client_size,
                );
            }
        }

        for artifact in minecraft::library_artifacts(&profile_json) {
            let dest = safe_join(&self.libraries_dir(), &artifact.path)?;
            check(&dest, &artifact.sha1, artifact.size);
        }

        let (index_id, _url, index_sha1, index_size) = minecraft::asset_index(&version_json)?;
        let index_dest = self.asset_indexes_dir().join(format!("{index_id}.json"));
        check(&index_dest, &index_sha1, index_size);
        let index_json: Value = serde_json::from_slice(
            &fs::read(&index_dest).map_err(|error| format!("failed to read asset index: {error}"))?,
        )
        .map_err(|error| format!("failed to parse asset index: {error}"))?;
        for object in minecraft::asset_objects(&index_json) {
            checked += 1;
            let prefix = &object.hash[..2.min(object.hash.len())];
            let dest = self.assets_objects_dir().join(prefix).join(&object.hash);
            if !dest.exists() {
                missing += 1;
            } else if !verified
                && download::sha1_file(&dest)
                    .map(|actual| !actual.eq_ignore_ascii_case(&object.hash))
                    .unwrap_or(true)
            {
                corrupt += 1;
            }
        }

        if !verified && missing == 0 && corrupt == 0 {
            let _ = fs::write(&verified_marker, format!("{client_sha1}\n"));
        }

        Ok(VerifyReport {
            version,
            checked,
            missing,
            corrupt,
            ok: missing == 0 && corrupt == 0,
        })
    }

    // ------------------------------------------------------------------
    // Mod installs (Modrinth) and modpack installs
    // ------------------------------------------------------------------

    /// Starts a Modrinth mod install for an instance. The instance must be
    /// Minecraft Original with NeoForge or Fabric — Vanilla profiles cannot
    /// receive mods. Compatibility (Minecraft version + loader + required
    /// dependencies) is resolved BEFORE the job is registered, so obviously
    /// incompatible mods fail fast without spawning a download.
    pub fn start_mod_install(
        &self,
        instance_id: &str,
        project_id: &str,
        version_id: &str,
    ) -> Result<String, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("mods are only available for Minecraft Original".to_string());
        }
        let loader = instance
            .loader_type
            .ok_or_else(|| "instance has no loader_type".to_string())?;
        let loader_slug = crate::modrinth::loader_slug(loader)
            .ok_or_else(|| "Vanilla profiles cannot install mods".to_string())?;
        let mc_version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;

        {
            let active_instances = self.inner.active_instances.lock().expect("active instances lock");
            if active_instances.contains(instance_id) {
                return Err("an install is already running for this instance".to_string());
            }
        }

        let client = build_agent(120);
        let version = crate::modrinth::get_version(&client, version_id)?;
        // Fail fast on hard incompatibility before registering the job.
        crate::mods::resolve_install(
            &client,
            &version,
            project_id,
            &version.name,
            &mc_version,
            loader_slug,
        )?;

        let job_id = Uuid::new_v4().to_string();
        let version_key = format!("mod-{version_id}");
        let state = InstallState::new(&job_id, instance_id, &version.name);
        self.register_job(&job_id, state, Some(instance_id), &version_key);

        let manager = self.clone();
        let job = job_id.clone();
        let iid = instance_id.to_string();
        let pid = project_id.to_string();
        let vid = version_id.to_string();
        thread::spawn(move || manager.run_mod_install(&job, &iid, &pid, &vid));
        Ok(job_id)
    }

    /// Starts a bulk mod install for multiple mods at once. Resolves all
    /// dependencies across all mods and installs them in a single job.
    pub fn start_bulk_mod_install(
        &self,
        instance_id: &str,
        mods: &[(String, String)], // (project_id, version_id)
    ) -> Result<String, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        if instance.game_type != GameType::MinecraftOriginal {
            return Err("mods are only available for Minecraft Original".to_string());
        }
        let loader = instance
            .loader_type
            .ok_or_else(|| "instance has no loader_type".to_string())?;
        let loader_slug = crate::modrinth::loader_slug(loader)
            .ok_or_else(|| "Vanilla profiles cannot install mods".to_string())?;
        let mc_version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;

        {
            let active_instances = self.inner.active_instances.lock().expect("active instances lock");
            if active_instances.contains(instance_id) {
                return Err("an install is already running for this instance".to_string());
            }
        }

        let client = build_agent(120);
        let total_mods = mods.len();

        // Resolve all mods and their dependencies
        let mut all_resolved = Vec::new();
        let mut seen = HashSet::new();

        for (project_id, version_id) in mods {
            if seen.contains(&(project_id.clone(), version_id.clone())) {
                continue;
            }
            seen.insert((project_id.clone(), version_id.clone()));

            let version = crate::modrinth::get_version(&client, version_id)?;
            crate::mods::resolve_install(
                &client,
                &version,
                project_id,
                &version.name,
                &mc_version,
                loader_slug,
            )?;
            all_resolved.push((project_id.clone(), version_id.clone(), version.name.clone()));
        }

        let job_id = Uuid::new_v4().to_string();
        let mut state = InstallState::new(&job_id, instance_id, &format!("bulk {} mods", total_mods));
        state.done = 0;
        state.total = total_mods;
        self.register_job(&job_id, state, Some(instance_id), "bulk-mods");

        let manager = self.clone();
        let job = job_id.clone();
        let iid = instance_id.to_string();
        let resolved_mods = all_resolved.clone();
        thread::spawn(move || manager.run_bulk_mod_install(&job, &iid, &resolved_mods));
        Ok(job_id)
    }

    fn run_bulk_mod_install(
        &self,
        job_id: &str,
        instance_id: &str,
        mods: &[(String, String, String)], // (project_id, version_id, version_name)
    ) {
        let result = self.bulk_mod_install_inner(job_id, instance_id, mods);
        self.finish_job(job_id, instance_id, "bulk-mods", result);
    }

    fn bulk_mod_install_inner(
        &self,
        job_id: &str,
        instance_id: &str,
        mods: &[(String, String, String)],
    ) -> Result<(), String> {
        let client = build_agent(300);
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        let loader = instance
            .loader_type
            .ok_or_else(|| "instance has no loader_type".to_string())?;
        let loader_slug = crate::modrinth::loader_slug(loader)
            .ok_or_else(|| "Vanilla profiles cannot install mods".to_string())?;
        let mc_version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;

        let data_root = crate::users::active_user_root()?;
        let mods_dir = crate::mods::mods_dir(&data_root, &instance)?;
        let total = mods.len();

        for (idx, (project_id, version_id, version_name)) in mods.iter().enumerate() {
            self.update_state(job_id, |state| {
                state.stage = "install".to_string();
                state.current = format!("Installing {}/{}: {}", idx + 1, total, version_name);
                state.done = idx;
                state.total = total;
                state.percent = idx as f64 / total.max(1) as f64 * 100.0;
            });

            // Install each mod using download_resolved
            let version = crate::modrinth::get_version(&client, version_id)?;
            let mut resolved = crate::mods::resolve_install(
                &client,
                &version,
                project_id,
                version_name,
                &mc_version,
                loader_slug,
            )?;
            // Re-read each time: earlier mods of this batch add libraries.
            let present = crate::extras::installed_projects(&client, &mods_dir).unwrap_or_default();
            resolved
                .files
                .retain(|f| &f.project_id == project_id || !present.contains_key(&f.project_id));

            let cancel = std::sync::atomic::AtomicBool::new(false);
            let installed = crate::mods::download_resolved(
                &client,
                &data_root,
                &instance,
                &resolved,
                &cancel,
                &mut |file, downloaded, total| {
                    self.update_state(job_id, |state| {
                        state.stage = "download".to_string();
                        state.current = format!("Downloading: {}", file);
                        state.done = downloaded as usize;
                        state.total = total as usize;
                    });
                },
            )?;

            remove_replaced(&mods_dir, &present, &installed);

            // Record the installed mods in the index
            for (file_name, version, project_id) in installed {
                let _ = crate::mods::record_mod_source(
                    &data_root,
                    &instance.id,
                    &file_name,
                    &version,
                    &project_id,
                    None, // project_slug is not available in ModrinthVersion
                );
            }
        }

        self.update_state(job_id, |state| {
            state.stage = "done".to_string();
            state.current = "Bulk install completed".to_string();
            state.done = total;
        });

        Ok(())
    }

    fn run_mod_install(
        &self,
        job_id: &str,
        instance_id: &str,
        project_id: &str,
        version_id: &str,
    ) {
        let result = self.mod_install_inner(job_id, instance_id, project_id, version_id);
        self.finish_job(
            job_id,
            instance_id,
            &format!("mod-{version_id}"),
            result,
        );
    }

    fn mod_install_inner(
        &self,
        job_id: &str,
        instance_id: &str,
        project_id: &str,
        version_id: &str,
    ) -> Result<(), String> {
        let client = build_agent(300);
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        let loader = instance
            .loader_type
            .ok_or_else(|| "instance has no loader_type".to_string())?;
        let loader_slug = crate::modrinth::loader_slug(loader)
            .ok_or_else(|| "Vanilla profiles cannot install mods".to_string())?;
        let mc_version = instance
            .minecraft_version
            .clone()
            .ok_or_else(|| "instance has no minecraft_version".to_string())?;

        self.update_state(job_id, |state| {
            state.stage = "resolve".to_string();
            state.current = "Resolving mod and dependencies".to_string();
        });
        let version = crate::modrinth::get_version(&client, version_id)?;
        let mut resolved = crate::mods::resolve_install(
            &client,
            &version,
            project_id,
            &version.name,
            &mc_version,
            loader_slug,
        )?;
        let mods_dir = crate::mods::mods_dir(&self.user_root(), &instance)?;
        let present = crate::extras::installed_projects(&client, &mods_dir).unwrap_or_default();
        resolved
            .files
            .retain(|f| f.project_id == project_id || !present.contains_key(&f.project_id));
        if resolved.files.is_empty() {
            return Err("mod version has no downloadable files".to_string());
        }
        let bytes_total: u64 = resolved
            .files
            .iter()
            .filter_map(|f| f.file.size)
            .sum();
        self.update_state(job_id, |state| {
            state.stage = "download".to_string();
            state.total = resolved.files.len();
            state.done = 0;
            state.bytes_total = bytes_total;
            state.bytes_done = 0;
            state.percent = 0.0;
        });
        let cancel = self.cancel_flag(job_id).ok_or("missing cancel flag")?;
        let mut per_file: HashMap<String, u64> = HashMap::new();
        let installed = crate::mods::download_resolved(
            &client,
            &self.user_root(),
            &instance,
            &resolved,
            &*cancel,
            &mut |file_name, file_done, _size| {
                let delta = file_done.saturating_sub(*per_file.get(file_name).unwrap_or(&0));
                *per_file.entry(file_name.to_string()).or_insert(0) = file_done;
                self.update_state(job_id, |state| {
                    state.current = file_name.to_string();
                    state.bytes_done = state.bytes_done.saturating_add(delta);
                    state.percent = if state.bytes_total > 0 {
                        (state.bytes_done as f64 / state.bytes_total as f64 * 100.0).min(100.0)
                    } else {
                        0.0
                    };
                });
            },
        )?;
        self.update_state(job_id, |state| {
            state.stage = "index".to_string();
            state.current = "Updating mod index".to_string();
            state.done = installed.len();
        });
        crate::mods::record_installed(&self.user_root(), instance_id, &installed)?;
        remove_replaced(&mods_dir, &present, &installed);

        let mut summary = format!("Installed {} mod file(s)", installed.len());
        if !resolved.warnings.is_empty() {
            summary.push_str(&format!("; {} warning(s)", resolved.warnings.len()));
        }
        self.update_state(job_id, |state| state.result = Some(summary));
        Ok(())
    }

    /// Starts a modpack install into an existing instance. Files are
    /// downloaded from the pack's official URLs, hash-verified, and backed up
    /// before replacement.
    pub fn start_modpack_install(
        &self,
        instance_id: &str,
        modpack_id: &str,
    ) -> Result<String, String> {
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        // plan_install validates compatibility up front.
        let _plan = crate::modpacks::plan_install(&self.user_root(), &instance, modpack_id)?;

        {
            let active_instances = self.inner.active_instances.lock().expect("active instances lock");
            if active_instances.contains(instance_id) {
                return Err("an install is already running for this instance".to_string());
            }
        }

        let job_id = Uuid::new_v4().to_string();
        let version_key = format!("modpack-{modpack_id}");
        let pack_name = crate::modpacks::get_modpack(&self.user_root(), modpack_id)?
            .name;
        let state = InstallState::new(&job_id, instance_id, &pack_name);
        self.register_job(&job_id, state, Some(instance_id), &version_key);

        let manager = self.clone();
        let job = job_id.clone();
        let iid = instance_id.to_string();
        let mid = modpack_id.to_string();
        thread::spawn(move || manager.run_modpack_install(&job, &iid, &mid));
        Ok(job_id)
    }

    fn run_modpack_install(&self, job_id: &str, instance_id: &str, modpack_id: &str) {
        let result = self.modpack_install_inner(job_id, instance_id, modpack_id);
        self.finish_job(
            job_id,
            instance_id,
            &format!("modpack-{modpack_id}"),
            result,
        );
    }

    fn modpack_install_inner(
        &self,
        job_id: &str,
        instance_id: &str,
        modpack_id: &str,
    ) -> Result<(), String> {
        let client = build_agent(300);
        let store = InstanceStore::new(self.instances_dir());
        let instance = store.get(instance_id)?;
        let plan = crate::modpacks::plan_install(&self.user_root(), &instance, modpack_id)?;
        self.update_state(job_id, |state| {
            state.stage = "download".to_string();
            state.total = plan.files.len();
            state.done = 0;
            state.current = "Preparing".to_string();
            state.bytes_total = plan
                .files
                .iter()
                .filter_map(|f| f.downloads.iter().filter_map(|d| d.size).next())
                .sum();
        });
        let cancel = self.cancel_flag(job_id).ok_or("missing cancel flag")?;
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let installed = crate::modpacks::install_files(
            &client,
            &self.user_root(),
            &store,
            &instance,
            &plan,
            &stamp,
            &*cancel,
            &|done, total, path| {
                self.update_state(job_id, |state| {
                    state.done = done + 1;
                    state.total = total;
                    state.current = path.to_string();
                });
            },
        )?;
        let overrides = crate::modpacks::install_overrides(
            &self.user_root(),
            &store,
            &instance,
            modpack_id,
        )?;
        let mut summary = format!(
            "Installed {} file(s), {} override(s)",
            installed.len(),
            overrides
        );
        if !plan.manual_files.is_empty() {
            summary.push_str(&format!(
                "; {} file(s) require manual download",
                plan.manual_files.len()
            ));
        }
        self.update_state(job_id, |state| {
            state.stage = "done".to_string();
            state.result = Some(summary);
            state.percent = 100.0;
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::CreateInstanceInput;

    pub(super) fn original_input(loader: LoaderType, version: &str) -> CreateInstanceInput {
        CreateInstanceInput {
            name: "Test".to_string(),
            game_type: GameType::MinecraftOriginal,
            minecraft_version: Some(version.to_string()),
            loader_type: Some(loader),
            loader_version: match loader {
                LoaderType::Vanilla => None,
                _ => Some("21.1.238".to_string()),
            },
        }
    }

    pub(super) fn engine_input() -> CreateInstanceInput {
        CreateInstanceInput {
            name: "Engine".to_string(),
            game_type: GameType::NextCraftEngine,
            minecraft_version: None,
            loader_type: None,
            loader_version: None,
        }
    }

    #[test]
    fn safe_join_rejects_traversal() {
        let base = Path::new("base");
        assert!(safe_join(base, "com/example/lib.jar").is_ok());
        assert!(safe_join(base, "../escape.jar").is_err());
        assert!(safe_join(base, r"..\escape.jar").is_err());
        assert!(safe_join(base, r"C:\Windows\x.jar").is_err());
        assert!(safe_join(base, "/abs/x.jar").is_err());
    }

    #[test]
    fn rejects_install_for_nextcraft_engine() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = store.create(engine_input()).unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());
        let result = manager.start_minecraft_install(&instance.id);
        assert!(result.unwrap_err().contains("only available for Minecraft Original"));
    }

    #[test]
    fn rejects_install_for_non_vanilla_loader() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = store
            .create(original_input(LoaderType::NeoForge, SUPPORTED_VERSION))
            .unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());
        let result = manager.start_minecraft_install(&instance.id);
        assert!(result.unwrap_err().contains("loader-specific install command"));
    }

    #[test]
    fn rejects_install_for_invalid_version() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = store
            .create(original_input(LoaderType::Vanilla, "../evil"))
            .unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());
        let result = manager.start_minecraft_install(&instance.id);
        assert!(result.unwrap_err().contains("invalid Minecraft version id"));
    }

    #[test]
    fn accepts_any_manifest_version_for_vanilla_install() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        // Non-1.21.1 releases are valid: the install job is accepted and the
        // actual version resolution happens against the official manifest.
        let instance = store
            .create(original_input(LoaderType::Vanilla, "1.20.1"))
            .unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());
        let job = manager.start_minecraft_install(&instance.id);
        assert!(job.is_ok(), "expected install job, got {job:?}");
        manager.cancel(&job.unwrap());
    }

    #[test]
    fn verify_instance_fails_when_not_installed() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = store
            .create(original_input(LoaderType::Vanilla, SUPPORTED_VERSION))
            .unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());
        let result = manager.verify_instance(&instance.id);
        assert!(result.unwrap_err().contains("not installed"));
        assert!(manager.status_for_instance(&instance.id).is_none());
    }
}

#[cfg(test)]
mod smoke_tests {
    use super::tests::*;
    use super::*;
    use crate::instances::CreateInstanceInput;
    use std::time::{Duration, Instant};

    #[test]
    #[ignore]
    fn real_vanilla_1_21_1_install_smoke() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = store
            .create(original_input(LoaderType::Vanilla, SUPPORTED_VERSION))
            .unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());

        let java_dir = temp.path().join("java");
        let java = crate::java::detect_java(&java_dir, 21);
        assert!(
            java.iter().any(|item| item.compatible),
            "expected at least one compatible Java 21, found: {java:?}"
        );

        let job = manager.start_minecraft_install(&instance.id).unwrap();
        let started = Instant::now();
        loop {
            let state = manager.status(&job).expect("job state");
            eprintln!(
                "stage={} current={} {}/{} {:.1}%",
                state.stage, state.current, state.done, state.total, state.percent
            );
            if state.status != JobStatus::Running {
                assert_eq!(
                    state.status,
                    JobStatus::Done,
                    "install failed: {:?}",
                    state.error
                );
                break;
            }
            if started.elapsed() > Duration::from_secs(2400) {
                panic!("install timed out");
            }
            std::thread::sleep(Duration::from_secs(2));
        }

        let report = manager.verify_instance(&instance.id).unwrap();
        assert!(
            report.ok,
            "verify failed: missing={} corrupt={} checked={}",
            report.missing,
            report.corrupt,
            report.checked
        );
        let stored = store.get(&instance.id).unwrap();
        assert_eq!(stored.status, InstanceStatus::Installed);
    }

    #[test]
    #[ignore]
    fn real_vanilla_1_20_1_install_smoke() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let instance = store
            .create(original_input(LoaderType::Vanilla, "1.20.1"))
            .unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());

        let job = manager.start_minecraft_install(&instance.id).unwrap();
        let started = Instant::now();
        loop {
            let state = manager.status(&job).expect("job state");
            eprintln!(
                "stage={} current={} {}/{} {:.1}%",
                state.stage, state.current, state.done, state.total, state.percent
            );
            if state.status != JobStatus::Running {
                assert_eq!(
                    state.status,
                    JobStatus::Done,
                    "install failed: {:?}",
                    state.error
                );
                break;
            }
            if started.elapsed() > Duration::from_secs(2400) {
                panic!("install timed out");
            }
            std::thread::sleep(Duration::from_secs(2));
        }

        let report = manager.verify_instance(&instance.id).unwrap();
        assert!(
            report.ok,
            "verify failed: missing={} corrupt={} checked={}",
            report.missing,
            report.corrupt,
            report.checked
        );
        let stored = store.get(&instance.id).unwrap();
        assert_eq!(stored.status, InstanceStatus::Installed);
    }

    fn neoforge_input(version: &str) -> CreateInstanceInput {
        CreateInstanceInput {
            name: "NeoForge".to_string(),
            game_type: GameType::MinecraftOriginal,
            minecraft_version: Some(SUPPORTED_VERSION.to_string()),
            loader_type: Some(LoaderType::NeoForge),
            loader_version: Some(version.to_string()),
        }
    }

    fn latest_neoforge_version() -> String {
        let agent = build_agent(60);
        crate::neoforge::list_versions(&agent)
            .expect("failed to query NeoForge maven metadata")
            .into_iter()
            .next()
            .expect("no NeoForge versions for 1.21.1")
    }

    #[test]
    #[ignore]
    fn real_neoforge_install_smoke() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let version = latest_neoforge_version();
        let instance = store.create(neoforge_input(&version)).unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());

        let job = manager.start_neoforge_install(&instance.id).unwrap();
        let started = Instant::now();
        loop {
            let state = manager.status(&job).expect("job state");
            eprintln!(
                "stage={} current={} {}/{} {:.1}%",
                state.stage, state.current, state.done, state.total, state.percent
            );
            if state.status != JobStatus::Running {
                assert_eq!(
                    state.status,
                    JobStatus::Done,
                    "install failed: {:?}",
                    state.error
                );
                break;
            }
            if started.elapsed() > Duration::from_secs(2400) {
                panic!("install timed out");
            }
            std::thread::sleep(Duration::from_secs(2));
        }

        let report = manager.verify_instance(&instance.id).unwrap();
        assert!(
            report.ok,
            "verify failed: missing={} corrupt={} checked={}",
            report.missing,
            report.corrupt,
            report.checked
        );
        let stored = store.get(&instance.id).unwrap();
        assert_eq!(stored.status, InstanceStatus::Installed);
    }

    // Exercises the NeoForge install path against an already-populated
    // data root. Set NEXTCRAFT_NF_DATA_ROOT to a directory containing
    // flat data root (vanilla 1.21.1 files) and `instances/` to skip the large
    // vanilla download; existing files are checksum-verified, not re-fetched.
    #[test]
    #[ignore]
    fn real_neoforge_on_existing_shared_smoke() {
        let Ok(root) = std::env::var("NEXTCRAFT_NF_DATA_ROOT") else {
            eprintln!("NEXTCRAFT_NF_DATA_ROOT not set; skipping");
            return;
        };
        let data_root = PathBuf::from(root);
        let store = InstanceStore::new(data_root.join("instances"));
        let version = latest_neoforge_version();
        let instance = store.create(neoforge_input(&version)).unwrap();
        let manager = InstallManager::new(data_root);

        let job = manager.start_neoforge_install(&instance.id).unwrap();
        let started = Instant::now();
        loop {
            let state = manager.status(&job).expect("job state");
            eprintln!(
                "stage={} current={} {}/{} {:.1}%",
                state.stage, state.current, state.done, state.total, state.percent
            );
            if state.status != JobStatus::Running {
                assert_eq!(
                    state.status,
                    JobStatus::Done,
                    "install failed: {:?}",
                    state.error
                );
                break;
            }
            if started.elapsed() > Duration::from_secs(1200) {
                panic!("install timed out");
            }
            std::thread::sleep(Duration::from_secs(2));
        }

        // Vanilla assets may be absent in a hand-prepared shared dir; the
        // NeoForge-specific verification must still pass for libraries and
        // profile JSON.
        let report = manager.verify_instance(&instance.id).unwrap();
        assert!(
            report.checked > 0,
            "verify checked nothing: {report:?}"
        );
    }

    fn fabric_input(loader_version: &str) -> CreateInstanceInput {
        CreateInstanceInput {
            name: "Fabric".to_string(),
            game_type: GameType::MinecraftOriginal,
            minecraft_version: Some(SUPPORTED_VERSION.to_string()),
            loader_type: Some(LoaderType::Fabric),
            loader_version: Some(loader_version.to_string()),
        }
    }

    fn latest_fabric_loader_version() -> String {
        let agent = build_agent(60);
        crate::fabric::list_loader_versions(&agent)
            .expect("failed to query Fabric Meta API")
            .into_iter()
            .next()
            .expect("no stable Fabric loader versions for 1.21.1")
    }

    #[test]
    #[ignore]
    fn real_fabric_install_smoke() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let version = latest_fabric_loader_version();
        let instance = store.create(fabric_input(&version)).unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());

        let job = manager.start_fabric_install(&instance.id).unwrap();
        let started = Instant::now();
        loop {
            let state = manager.status(&job).expect("job state");
            eprintln!(
                "stage={} current={} {}/{} {:.1}%",
                state.stage, state.current, state.done, state.total, state.percent
            );
            if state.status != JobStatus::Running {
                assert_eq!(
                    state.status,
                    JobStatus::Done,
                    "install failed: {:?}",
                    state.error
                );
                break;
            }
            if started.elapsed() > Duration::from_secs(2400) {
                panic!("install timed out");
            }
            std::thread::sleep(Duration::from_secs(2));
        }

        let report = manager.verify_instance(&instance.id).unwrap();
        assert!(
            report.ok,
            "verify failed: missing={} corrupt={} checked={}",
            report.missing,
            report.corrupt,
            report.checked
        );
        let stored = store.get(&instance.id).unwrap();
        assert_eq!(stored.status, InstanceStatus::Installed);
    }

    // Exercises the Fabric install path against an already-populated
    // data root (flat layout: versions/, libraries/, assets/ directly
    // under the root). Set NEXTCRAFT_FAB_DATA_ROOT to reuse an existing
    // installation and skip the large vanilla download.
    #[test]
    #[ignore]
    fn real_fabric_on_existing_shared_smoke() {
        let Ok(root) = std::env::var("NEXTCRAFT_FAB_DATA_ROOT") else {
            eprintln!("NEXTCRAFT_FAB_DATA_ROOT not set; skipping");
            return;
        };
        let data_root = PathBuf::from(root);
        let store = InstanceStore::new(data_root.join("instances"));
        let version = latest_fabric_loader_version();
        let instance = store.create(fabric_input(&version)).unwrap();
        let manager = InstallManager::new(data_root);

        let job = manager.start_fabric_install(&instance.id).unwrap();
        let started = Instant::now();
        loop {
            let state = manager.status(&job).expect("job state");
            eprintln!(
                "stage={} current={} {}/{} {:.1}%",
                state.stage, state.current, state.done, state.total, state.percent
            );
            if state.status != JobStatus::Running {
                assert_eq!(
                    state.status,
                    JobStatus::Done,
                    "install failed: {:?}",
                    state.error
                );
                break;
            }
            if started.elapsed() > Duration::from_secs(1200) {
                panic!("install timed out");
            }
            std::thread::sleep(Duration::from_secs(2));
        }

        let report = manager.verify_instance(&instance.id).unwrap();
        assert!(
            report.checked > 0,
            "verify checked nothing: {report:?}"
        );
    }

    /// Real Modrinth mod install: picks the top search result for two well
    /// known Fabric mods, installs them into a fresh Fabric instance and
    /// verifies the mods folder + sidecar index.
    #[test]
    #[ignore]
    fn real_mod_install_smoke() {
        let temp = tempfile::tempdir().unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let loader_version = latest_fabric_loader_version();
        let instance = store.create(fabric_input(&loader_version)).unwrap();
        let manager = InstallManager::new(temp.path().to_path_buf());
        let agent = build_agent(120);

        let mut installed_files = Vec::new();
        for query in ["fabric api", "mod menu"] {
            let search = crate::modrinth::search_projects(
                &agent, query, SUPPORTED_VERSION, "fabric", "downloads", 3, 0,
            )
            .expect("modrinth search failed");
            let hit = search
                .hits
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("no Modrinth results for {query}"));
            let versions = crate::modrinth::project_versions(
                &agent, &hit.project_id, SUPPORTED_VERSION, "fabric",
            )
            .expect("modrinth versions failed");
            let version = versions
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("no compatible versions for {}", hit.title));
            eprintln!(
                "installing {} {} ({})",
                hit.title, version.version_number, version.id
            );

            let job = manager
                .start_mod_install(&instance.id, &hit.project_id, &version.id)
                .expect("start_mod_install failed");
            let started = Instant::now();
            loop {
                let state = manager.status(&job).expect("job state");
                eprintln!(
                    "stage={} current={} {}/{} {:.1}%",
                    state.stage, state.current, state.done, state.total, state.percent
                );
                if state.status != JobStatus::Running {
                    assert_eq!(
                        state.status,
                        JobStatus::Done,
                        "mod install failed: {:?}",
                        state.error
                    );
                    break;
                }
                if started.elapsed() > Duration::from_secs(900) {
                    panic!("mod install timed out");
                }
                std::thread::sleep(Duration::from_secs(2));
            }
            for file in &version.files {
                installed_files.push(file.filename.clone());
            }
        }

        let mods = crate::mods::list_mods(&temp.path().to_path_buf(), &instance).unwrap();
        assert!(
            mods.len() >= 2,
            "expected at least 2 installed mods, got {}: {:?}",
            mods.len(),
            mods.iter().map(|m| &m.file_name).collect::<Vec<_>>()
        );
        for name in &installed_files {
            assert!(
                mods.iter().any(|m| m.file_name == *name),
                "installed mod file missing from listing: {name}"
            );
        }
        // Enable/disable roundtrip on the first mod.
        let first = mods[0].file_name.clone();
        crate::mods::set_mod_enabled(&temp.path().to_path_buf(), &instance, &first, false)
            .unwrap();
        let after = crate::mods::list_mods(&temp.path().to_path_buf(), &instance).unwrap();
        assert!(!after.iter().find(|m| m.file_name == first).unwrap().enabled);
        crate::mods::set_mod_enabled(&temp.path().to_path_buf(), &instance, &first, true)
            .unwrap();
    }
}
