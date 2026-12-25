use serde::Serialize;
use serde_json::{json, Value};
use tracing::info;

use crate::auth::{AuthManager, AuthStatus, DevicePrompt};
use crate::installer::{InstallManager, InstallState, VerifyReport};
use crate::instances::{
    CreateInstanceInput, DeleteInstanceInput, DuplicateInstanceInput, Instance, InstanceStore,
    RenameInstanceInput, UpdateInstanceSettingsInput,
};
use crate::java::{self, JavaInfo};
use crate::launch::{DiagnosticsInfo, GameStatus, LaunchInfo, LaunchManager};
use crate::minecraft;
use crate::paths;
use ureq::Agent;
use tauri::State;

#[derive(Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub os: String,
    pub os_version: String,
    pub app_version: String,
}

#[derive(Serialize)]
pub struct DataDirInfo {
    pub path: String,
    pub exists: bool,
}

#[derive(Serialize)]
pub struct EnsureDataDirResult {
    pub path: String,
    pub root_existed: bool,
    pub created_dirs: Vec<String>,
}

#[tauri::command]
pub fn get_app_info() -> Result<AppInfo, String> {
    let info = os_info::get();
    let app = AppInfo {
        name: "NextCraft Launcher".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: info.os_type().to_string(),
        os_version: info.version().to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    info!("get_app_info -> {} {} {}", app.os, app.os_version, app.app_version);
    Ok(app)
}

#[tauri::command]
pub fn get_data_dir() -> Result<DataDirInfo, String> {
    let (path, exists) = paths::data_root_exists()?;
    let result = DataDirInfo {
        path: path.display().to_string(),
        exists,
    };
    info!("get_data_dir -> {} exists={}", result.path, result.exists);
    Ok(result)
}

#[tauri::command]
pub fn ensure_data_dir() -> Result<EnsureDataDirResult, String> {
    let (path, root_existed, created_dirs) = paths::ensure_data_root()?;
    let result = EnsureDataDirResult {
        path: path.display().to_string(),
        root_existed,
        created_dirs,
    };
    info!(
        "ensure_data_dir -> {} root_existed={} created={}",
        result.path,
        result.root_existed,
        result.created_dirs.len()
    );
    Ok(result)
}

#[tauri::command]
pub fn legacy_data_info() -> Result<paths::LegacyDataInfo, String> {
    let info = paths::legacy_data_info()?;
    info!("legacy_data_info -> exists={} files={}", info.exists, info.files);
    Ok(info)
}

#[tauri::command]
pub fn migrate_legacy_data() -> Result<paths::MigrationReport, String> {
    let report = paths::migrate_legacy_data()?;
    info!(
        "migrate_legacy_data -> files={} backup={}",
        report.migrated_files, report.backup_path
    );
    Ok(report)
}

fn instance_store() -> Result<InstanceStore, String> {
    Ok(InstanceStore::new(paths::instances_dir()?))
}

#[tauri::command]
pub fn list_instances() -> Result<Vec<Instance>, String> {
    let instances = instance_store()?.list()?;
    info!("list_instances -> {}", instances.len());
    Ok(instances)
}

#[tauri::command]
pub fn get_instance(id: String) -> Result<Instance, String> {
    let instance = instance_store()?.get(&id)?;
    info!("get_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command]
pub fn create_instance(input: CreateInstanceInput) -> Result<Instance, String> {
    let instance = instance_store()?.create(input)?;
    info!("create_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command]
pub fn rename_instance(input: RenameInstanceInput) -> Result<Instance, String> {
    let instance = instance_store()?.rename(input)?;
    info!("rename_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command]
pub fn duplicate_instance(input: DuplicateInstanceInput) -> Result<Instance, String> {
    let instance = instance_store()?.duplicate(input)?;
    info!("duplicate_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command]
pub fn delete_instance(input: DeleteInstanceInput) -> Result<(), String> {
    instance_store()?.delete(input)?;
    info!("delete_instance -> ok");
    Ok(())
}

#[tauri::command]
pub fn update_instance_settings(input: UpdateInstanceSettingsInput) -> Result<Instance, String> {
    let instance = instance_store()?.update_settings(input)?;
    info!("update_instance_settings -> {}", instance.id);
    Ok(instance)
}

fn http_agent() -> Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(30))
        .timeout_read(std::time::Duration::from_secs(120))
        .build()
}

#[tauri::command]
pub fn detect_java(mc_version: String) -> Result<Vec<JavaInfo>, String> {
    let required = java::required_java_major(&mc_version)?;
    let java_dir = paths::java_dir()?;
    let detected = java::detect_java(&java_dir, required);
    info!("detect_java -> {} candidates", detected.len());
    Ok(detected)
}

#[tauri::command]
pub fn validate_java_path(path: String, mc_version: String) -> Result<JavaInfo, String> {
    let required = java::required_java_major(&mc_version)?;
    java::validate_java_path(&path, required)
}

#[tauri::command]
pub fn minecraft_versions() -> Result<Vec<String>, String> {
    let client = http_agent();
    let manifest = minecraft::fetch_version_manifest(&client)?;
    let versions = manifest
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| "version manifest has no versions".to_string())?
        .iter()
        .filter_map(|entry| entry.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    Ok(versions)
}

#[tauri::command]
pub fn minecraft_version_info(version: String) -> Result<Value, String> {
    let client = http_agent();
    let manifest = minecraft::fetch_version_manifest(&client)?;
    let url = minecraft::find_version_url(&manifest, &version)?;
    let version_json = minecraft::fetch_version_json(&client, &url)?;
    let (index_id, _index_url, _index_sha1, _index_size) = minecraft::asset_index(&version_json)?;
    let java_major = minecraft::required_java(&version_json).unwrap_or(8);
    Ok(json!({
        "id": version,
        "java_major": java_major,
        "asset_index": index_id,
    }))
}

#[tauri::command]
pub fn start_minecraft_install(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_minecraft_install(&instance_id)?;
    info!("start_minecraft_install -> job {job_id} for {instance_id}");
    Ok(job_id)
}

#[tauri::command]
pub fn install_status(
    job_id: String,
    manager: State<'_, InstallManager>,
) -> Result<Option<InstallState>, String> {
    Ok(manager.status(&job_id))
}

#[tauri::command]
pub fn install_status_for_instance(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<Option<InstallState>, String> {
    Ok(manager.status_for_instance(&instance_id))
}

#[tauri::command]
pub fn cancel_install(job_id: String, manager: State<'_, InstallManager>) -> Result<bool, String> {
    Ok(manager.cancel(&job_id))
}

#[tauri::command]
pub fn verify_instance(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<VerifyReport, String> {
    manager.verify_instance(&instance_id)
}

#[tauri::command]
pub fn neoforge_versions() -> Result<Vec<String>, String> {
    let client = http_agent();
    let versions = crate::neoforge::list_versions(&client)?;
    info!("neoforge_versions -> {} releases", versions.len());
    Ok(versions)
}

#[tauri::command]
pub fn start_neoforge_install(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_neoforge_install(&instance_id)?;
    info!("start_neoforge_install -> job {job_id} for {instance_id}");
    Ok(job_id)
}

#[tauri::command]
pub fn fabric_loader_versions() -> Result<Vec<String>, String> {
    let client = http_agent();
    let versions = crate::fabric::list_loader_versions(&client)?;
    info!("fabric_loader_versions -> {} releases", versions.len());
    Ok(versions)
}

#[tauri::command]
pub fn start_fabric_install(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_fabric_install(&instance_id)?;
    info!("start_fabric_install -> job {job_id} for {instance_id}");
    Ok(job_id)
}

#[tauri::command]
pub fn start_java_install(manager: State<'_, InstallManager>) -> Result<String, String> {
    let job_id = manager.start_java_install()?;
    info!("start_java_install -> job {job_id}");
    Ok(job_id)
}

#[tauri::command]
pub fn auth_status(auth: State<'_, AuthManager>) -> AuthStatus {
    auth.status()
}

#[tauri::command]
pub fn begin_microsoft_login(auth: State<'_, AuthManager>) -> Result<DevicePrompt, String> {
    let prompt = auth.begin_device_login()?;
    info!("begin_microsoft_login -> user_code {}", prompt.user_code);
    Ok(prompt)
}

#[tauri::command]
pub fn cancel_microsoft_login(auth: State<'_, AuthManager>) -> bool {
    auth.cancel_device_login()
}

#[tauri::command]
pub fn microsoft_logout(auth: State<'_, AuthManager>) -> Result<(), String> {
    auth.logout()?;
    info!("microsoft_logout -> ok");
    Ok(())
}

/// Opens the Microsoft sign-in page shown by the device-code flow. The URL is
/// taken from the pending prompt stored in the backend, never from the
/// frontend, and is restricted to official Microsoft domains.
#[tauri::command]
pub fn open_login_page(auth: State<'_, AuthManager>) -> Result<(), String> {
    let status = auth.status();
    let uri = status
        .prompt
        .map(|prompt| prompt.verification_uri_complete.unwrap_or(prompt.verification_uri))
        .ok_or_else(|| "no sign-in in progress".to_string())?;
    let allowed = uri.starts_with("https://www.microsoft.com/")
        || uri.starts_with("https://login.live.com/")
        || uri.starts_with("https://login.microsoftonline.com/");
    if !allowed {
        return Err("refusing to open non-Microsoft URL".to_string());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/c", "start", "", &uri])
            .spawn()
            .map_err(|error| format!("failed to open browser: {error}"))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(&uri)
            .spawn()
            .map_err(|error| format!("failed to open browser: {error}"))?;
    }
    info!("open_login_page -> opened Microsoft sign-in page");
    Ok(())
}

#[tauri::command]
pub fn launch_game(
    instance_id: String,
    installs: State<'_, InstallManager>,
    launches: State<'_, LaunchManager>,
    auth: State<'_, AuthManager>,
) -> Result<LaunchInfo, String> {
    let report = installs.verify_instance(&instance_id)?;
    if !report.ok {
        return Err(format!(
            "installed files failed verification (missing={}, corrupt={}); reinstall Minecraft",
            report.missing, report.corrupt
        ));
    }
    let session = auth.session()?;
    let info = launches.launch(&instance_id, &session)?;
    info!("launch_game -> pid {} for {}", info.pid, instance_id);
    Ok(info)
}

#[tauri::command]
pub fn game_status(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Option<GameStatus> {
    launches.status(&instance_id)
}

#[tauri::command]
pub fn stop_game(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Result<bool, String> {
    let stopped = launches.stop(&instance_id)?;
    info!("stop_game -> {} for {}", stopped, instance_id);
    Ok(stopped)
}

#[tauri::command]
pub fn open_game_log(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Result<String, String> {
    let path = launches.log_path(&instance_id)?;
    if !path.exists() {
        return Err("game log does not exist yet".to_string());
    }
    let path_string = path.display().to_string();
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/c", "start", "", &path_string])
            .spawn()
            .map_err(|error| format!("failed to open log: {error}"))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(&path_string)
            .spawn()
            .map_err(|error| format!("failed to open log: {error}"))?;
    }
    info!("open_game_log -> {}", path_string);
    Ok(path_string)
}

#[tauri::command]
pub fn game_diagnostics(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Result<DiagnosticsInfo, String> {
    let info = launches.diagnostics(&instance_id)?;
    info!(
        "game_diagnostics -> {} state={} exit_code={:?}",
        instance_id, info.state, info.exit_code
    );
    Ok(info)
}

fn open_path_in_explorer(path: &std::path::Path) -> Result<(), String> {
    let target = path.display().to_string();
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&target)
            .spawn()
            .map_err(|error| format!("failed to open folder: {error}"))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|error| format!("failed to open folder: {error}"))?;
    }
    Ok(())
}

/// Opens the instance's isolated game directory in the system file manager.
#[tauri::command]
pub fn open_instance_folder(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Result<String, String> {
    let path = launches.game_dir_path(&instance_id)?;
    if !path.exists() {
        return Err("game directory does not exist yet".to_string());
    }
    open_path_in_explorer(&path)?;
    let path_string = path.display().to_string();
    info!("open_instance_folder -> {}", path_string);
    Ok(path_string)
}

/// Opens the newest crash report for the instance, if one exists.
#[tauri::command]
pub fn open_crash_report(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Result<String, String> {
    let path = launches
        .latest_crash_report(&instance_id)?
        .ok_or_else(|| "no crash reports found".to_string())?;
    let path_string = path.display().to_string();
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/c", "start", "", &path_string])
            .spawn()
            .map_err(|error| format!("failed to open crash report: {error}"))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(&path_string)
            .spawn()
            .map_err(|error| format!("failed to open crash report: {error}"))?;
    }
    info!("open_crash_report -> {}", path_string);
    Ok(path_string)
}
