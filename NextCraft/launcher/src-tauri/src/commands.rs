use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use tracing::{info, warn};

use crate::auth::{AuthManager, AuthStatus, DevicePrompt, McProfile, MinecraftSession};
use crate::installer::{InstallManager, InstallState, VerifyReport};
use crate::instances::{
    CreateInstanceInput, DeleteInstanceInput, DuplicateInstanceInput, GameType, Instance,
    InstanceStore, RenameInstanceInput, UpdateInstanceSettingsInput,
};
use crate::java::{self, JavaInfo};
use crate::launch::{DiagnosticsInfo, GameStatus, LaunchInfo, LaunchManager};
use crate::minecraft;
use crate::modpacks::{self, Modpack};
use crate::mods::{self, InstalledMod};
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
    world: Option<String>,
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
    let session = match auth.session() {
        Ok(session) => session,
        Err(error) => {
            // Dev-only escape hatch: NEXTCRAFT_DEV_OFFLINE=1 lets developers
            // spawn the real client JVM without a Microsoft session to test
            // the launch pipeline (classpath, natives, Java, window). The
            // token is intentionally invalid — the Minecraft client itself
            // still enforces authentication and will show its own error, so
            // this does NOT bypass license verification.
            if std::env::var("NEXTCRAFT_DEV_OFFLINE")
                .map(|value| matches!(value.trim(), "1" | "true" | "yes"))
                .unwrap_or(false)
            {
                warn!("launch_game -> dev offline session (NEXTCRAFT_DEV_OFFLINE)");
                MinecraftSession {
                    access_token: "0".repeat(32),
                    profile: McProfile {
                        name: "DevPlayer".to_string(),
                        uuid: "00000000000000000000000000000001".to_string(),
                    },
                    xuid: "0".to_string(),
                    client_id: "dev-offline".to_string(),
                }
            } else {
                // Понятные сообщения вместо технических деталей OAuth/client ID.
                return Err(if error.contains("client ID") || error.contains("not configured") {
                    "Для запуска Minecraft Original нужен вход в Microsoft-аккаунт. \
                     Войдите через Microsoft в карточке сборки (учётные данные настраиваются \
                     через NEXTCRAFT_MS_CLIENT_ID или microsoft_client_id в data/config.json)."
                        .to_string()
                } else if error.contains("not signed in") {
                    "Требуется авторизация Microsoft: официальный Minecraft запускается \
                     только с действующей лицензией аккаунта Minecraft Java Edition."
                        .to_string()
                } else {
                    error
                });
            }
        }
    };
    let info = launches.launch(&instance_id, &session, world.as_deref())?;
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

// ---------------------------------------------------------------------------
// Modrinth catalog
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn modrinth_search(
    query: String,
    minecraft_version: String,
    loader: String,
    sort: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<crate::modrinth::ModrinthSearchResult, String> {
    let client = http_agent();
    let result = crate::modrinth::search_projects(
        &client,
        &query,
        &minecraft_version,
        &loader,
        sort.as_deref().unwrap_or("relevance"),
        limit.unwrap_or(24),
        offset.unwrap_or(0),
    )?;
    info!("modrinth_search -> {} hits", result.hits.len());
    Ok(result)
}

#[tauri::command]
pub fn modrinth_project(id: String) -> Result<crate::modrinth::ModrinthProject, String> {
    let client = http_agent();
    crate::modrinth::get_project(&client, &id)
}

#[tauri::command]
pub fn modrinth_project_versions(
    project_id: String,
    minecraft_version: String,
    loader: String,
) -> Result<Vec<crate::modrinth::ModrinthVersion>, String> {
    let client = http_agent();
    crate::modrinth::project_versions(&client, &project_id, &minecraft_version, &loader)
}

#[tauri::command]
pub fn start_mod_install(
    instance_id: String,
    project_id: String,
    version_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_mod_install(&instance_id, &project_id, &version_id)?;
    info!("start_mod_install -> job {job_id} for {instance_id}");
    Ok(job_id)
}

// ---------------------------------------------------------------------------
// Installed mods per instance
// ---------------------------------------------------------------------------

/// Root used by all user-scoped data (instances, modpacks, stats, backups,
/// worlds). Resolves to `data/users/<active>/`; commands that need the
/// shared root (libraries, java, versions) go through `paths::` directly.
fn data_root() -> Result<std::path::PathBuf, String> {
    crate::users::active_user_root()
}

#[tauri::command]
pub fn list_instance_mods(instance_id: String) -> Result<Vec<InstalledMod>, String> {
    let root = data_root()?;
    let store = instance_store()?;
    let instance = store.get(&instance_id)?;
    let mods = mods::list_mods(&root, &instance)?;
    info!("list_instance_mods -> {} mods for {}", mods.len(), instance_id);
    Ok(mods)
}

#[tauri::command]
pub fn set_mod_enabled(
    instance_id: String,
    file_name: String,
    enabled: bool,
) -> Result<(), String> {
    let root = data_root()?;
    let store = instance_store()?;
    let instance = store.get(&instance_id)?;
    mods::set_mod_enabled(&root, &instance, &file_name, enabled)
}

#[tauri::command]
pub fn delete_mod(
    instance_id: String,
    file_name: String,
    confirm_name: String,
) -> Result<(), String> {
    let root = data_root()?;
    let store = instance_store()?;
    let instance = store.get(&instance_id)?;
    mods::delete_mod(&root, &instance, &file_name, &confirm_name)
}

/// Opens the instance's mods folder in the system file manager.
#[tauri::command]
pub fn open_mods_folder(instance_id: String) -> Result<String, String> {
    let root = data_root()?;
    let store = instance_store()?;
    let instance = store.get(&instance_id)?;
    let dir = mods::mods_dir(&root, &instance)?;
    if !dir.exists() {
        return Err("mods folder does not exist yet".to_string());
    }
    open_path_in_explorer(&dir)?;
    let path_string = dir.display().to_string();
    info!("open_mods_folder -> {}", path_string);
    Ok(path_string)
}

// ---------------------------------------------------------------------------
// Modpacks ("сборки")
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateModpackInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub minecraft_version: String,
    pub loader_type: crate::instances::LoaderType,
    pub loader_version: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameModpackInput {
    pub id: String,
    pub name: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackFileInput {
    pub modpack_id: String,
    pub path: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackModInput {
    pub modpack_id: String,
    pub version_id: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInstanceFromModpackInput {
    pub modpack_id: String,
    pub name: String,
}

#[tauri::command]
pub fn list_modpacks() -> Result<Vec<modpacks::ModpackSummary>, String> {
    let packs = modpacks::list_modpacks(&data_root()?)?;
    info!("list_modpacks -> {} packs", packs.len());
    Ok(packs)
}

#[tauri::command]
pub fn get_modpack(id: String) -> Result<Modpack, String> {
    modpacks::get_modpack(&data_root()?, &id)
}

#[tauri::command]
pub fn create_modpack(input: CreateModpackInput) -> Result<Modpack, String> {
    let pack = modpacks::create_modpack(
        &data_root()?,
        &input.name,
        &input.description,
        &input.minecraft_version,
        input.loader_type,
        input.loader_version,
    )?;
    info!("create_modpack -> {} ({})", pack.id, pack.name);
    Ok(pack)
}

#[tauri::command]
pub fn rename_modpack(input: RenameModpackInput) -> Result<Modpack, String> {
    modpacks::rename_modpack(&data_root()?, &input.id, &input.name)
}

#[tauri::command]
pub fn delete_modpack(id: String) -> Result<(), String> {
    modpacks::delete_modpack(&data_root()?, &id)
}

#[tauri::command]
pub fn add_modpack_mod(input: ModpackModInput) -> Result<Modpack, String> {
    let client = http_agent();
    modpacks::add_modrinth_version(&client, &data_root()?, &input.modpack_id, &input.version_id)
}

#[tauri::command]
pub fn remove_modpack_file(input: ModpackFileInput) -> Result<Modpack, String> {
    modpacks::remove_modpack_file(&data_root()?, &input.modpack_id, &input.path)
}

/// Imports an `.mrpack` (or plain zip with `modrinth.index.json`) into the
/// modpack store. Returns the created modpack.
#[tauri::command]
pub fn import_modpack(path: String) -> Result<Modpack, String> {
    let pack = modpacks::import_mrpack(&data_root()?, std::path::Path::new(&path))?;
    info!("import_modpack -> {} ({}) from {}", pack.id, pack.name, path);
    Ok(pack)
}

/// Exports a modpack to `dest` (usually picked via the save dialog). When
/// `dest` is empty the file lands in `data/modpacks/exports/<name>.mrpack`.
#[tauri::command]
pub fn export_modpack(id: String, dest: Option<String>) -> Result<String, String> {
    let root = data_root()?;
    let pack = modpacks::get_modpack(&root, &id)?;
    let target = match dest.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(path) => std::path::PathBuf::from(path),
        None => {
            let exports = root.join("modpacks").join("exports");
            std::fs::create_dir_all(&exports)
                .map_err(|error| format!("failed to create {}: {error}", exports.display()))?;
            exports.join(format!("{}.mrpack", pack.name.replace(' ', "-")))
        }
    };
    modpacks::export_mrpack(&root, &id, &target)?;
    info!("export_modpack -> {}", target.display());
    Ok(target.display().to_string())
}

#[tauri::command]
pub fn install_modpack(
    instance_id: String,
    modpack_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_modpack_install(&instance_id, &modpack_id)?;
    info!("install_modpack -> job {job_id} for {instance_id}");
    Ok(job_id)
}

/// Creates a new Minecraft Original profile pre-configured with the modpack's
/// Minecraft version and loader. Installing the game and the pack are
/// separate explicit steps afterwards.
#[tauri::command]
pub fn create_instance_from_modpack(
    input: CreateInstanceFromModpackInput,
) -> Result<Instance, String> {
    let root = data_root()?;
    let pack = modpacks::get_modpack(&root, &input.modpack_id)?;
    let instance = instance_store()?.create(crate::instances::CreateInstanceInput {
        name: input.name,
        game_type: GameType::MinecraftOriginal,
        minecraft_version: Some(pack.minecraft_version.clone()),
        loader_type: Some(pack.loader_type),
        loader_version: pack.loader_version.clone(),
    })?;
    info!(
        "create_instance_from_modpack -> {} ({}) from {}",
        instance.id, instance.name, pack.id
    );
    Ok(instance)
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

// ---------------------------------------------------------------------------
// NextCraft Engine worlds + guest profile (Stage L9)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn engine_status() -> crate::engine::EngineStatus {
    crate::engine::engine_status()
}

#[tauri::command]
pub fn list_engine_worlds() -> Result<Vec<crate::engine::EngineWorldInfo>, String> {
    let worlds = crate::engine::list_worlds()?;
    info!("list_engine_worlds -> {} worlds", worlds.len());
    Ok(worlds)
}

#[tauri::command]
pub fn create_engine_world(
    input: crate::engine::CreateEngineWorldInput,
) -> Result<crate::engine::EngineWorldInfo, String> {
    let world = crate::engine::create_world(&input)?;
    info!("create_engine_world -> {} (seed {})", world.name, world.seed);
    Ok(world)
}

#[tauri::command]
pub fn delete_engine_world(name: String, confirm_name: String) -> Result<(), String> {
    crate::engine::delete_world(&name, &confirm_name)?;
    info!("delete_engine_world -> {}", name);
    Ok(())
}

#[tauri::command]
pub fn launch_engine_world(
    world: String,
    render_distance: Option<u32>,
    backend: Option<String>,
    manager: State<'_, crate::engine::EngineManager>,
) -> Result<crate::engine::EngineLaunchInfo, String> {
    let info = manager.launch(&world, render_distance, backend)?;
    info!("launch_engine_world -> pid {} world {}", info.pid, info.world);
    Ok(info)
}

#[tauri::command]
pub fn engine_game_status(
    world: String,
    manager: State<'_, crate::engine::EngineManager>,
) -> crate::engine::EngineGameStatus {
    manager.status(&world)
}

#[tauri::command]
pub fn stop_engine_game(
    world: String,
    manager: State<'_, crate::engine::EngineManager>,
) -> Result<bool, String> {
    let stopped = manager.stop(&world)?;
    info!("stop_engine_game -> {} world {}", stopped, world);
    Ok(stopped)
}

#[tauri::command]
pub fn guest_profile() -> crate::guest::GuestProfile {
    crate::guest::get_profile()
}

#[tauri::command]
pub fn set_guest_name(name: String) -> Result<crate::guest::GuestProfile, String> {
    let profile = crate::guest::set_name(&name)?;
    info!("set_guest_name -> {}", profile.name);
    Ok(profile)
}

/// Opens the engine log file for a world in the system file manager.
#[tauri::command]
pub fn open_engine_log(world: String) -> Result<String, String> {
    let name = crate::engine::sanitize_world_name(&world)?;
    // Log path is only known while the process is tracked; fall back to the
    // newest log file for this world in data/engine/logs/.
    let logs = crate::engine::engine_root()?.join("logs");
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if logs.is_dir() {
        for entry in std::fs::read_dir(&logs).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let file = entry.file_name().to_string_lossy().to_string();
            if file.starts_with(&format!("engine-{name}-")) && file.ends_with(".log") {
                candidates.push(entry.path());
            }
        }
    }
    candidates.sort();
    let path = candidates
        .pop()
        .ok_or_else(|| "лог игры ещё не создан".to_string())?;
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
    info!("open_engine_log -> {}", path_string);
    Ok(path_string)
}

// ---------------------------------------------------------------------------
// Stage L15 — worlds, backups, statistics
// ---------------------------------------------------------------------------

use crate::{backups, sessions, worlds};

fn world_in_use(launches: &LaunchManager, instance_id: &str) -> bool {
    launches
        .status(instance_id)
        .map(|status| status.running)
        .unwrap_or(false)
}

#[tauri::command]
pub fn list_worlds(instance_id: Option<String>) -> Result<Vec<worlds::WorldInfo>, String> {
    worlds::list_worlds(&data_root()?, instance_id.as_deref())
}

#[tauri::command]
pub fn world_cover(instance_id: String, world: String) -> Result<Option<String>, String> {
    worlds::world_cover(&data_root()?, &instance_id, &world)
}

#[tauri::command]
pub fn rename_world(
    instance_id: String,
    world: String,
    name: String,
) -> Result<String, String> {
    worlds::rename_world_display(&data_root()?, &instance_id, &world, &name)
}

#[tauri::command]
pub fn world_backups(
    instance_id: String,
    world: String,
) -> Result<Vec<worlds::WorldBackup>, String> {
    backups::list_backups(&data_root()?, &instance_id, &world)
}

#[tauri::command]
pub fn backup_world(
    instance_id: String,
    world: String,
    launches: State<'_, LaunchManager>,
) -> Result<worlds::WorldBackup, String> {
    if world_in_use(&launches, &instance_id) {
        return Err("мир используется запущенной игрой — дождитесь завершения".to_string());
    }
    backups::create_backup(&data_root()?, &instance_id, &world)
}

#[tauri::command]
pub fn restore_world_backup(
    instance_id: String,
    world: String,
    file_name: String,
    launches: State<'_, LaunchManager>,
) -> Result<String, String> {
    if world_in_use(&launches, &instance_id) {
        return Err("мир используется запущенной игрой — дождитесь завершения".to_string());
    }
    backups::restore_backup(&data_root()?, &instance_id, &world, &file_name)
}

#[tauri::command]
pub fn delete_world_backup(
    instance_id: String,
    world: String,
    file_name: String,
) -> Result<(), String> {
    backups::delete_backup(&data_root()?, &instance_id, &world, &file_name)
}

/// Deletes a world. A verified ZIP backup is created first (mandatory —
/// deletion fails if the backup cannot be created).
#[tauri::command]
pub fn delete_world(
    instance_id: String,
    world: String,
    launches: State<'_, LaunchManager>,
) -> Result<worlds::WorldBackup, String> {
    if world_in_use(&launches, &instance_id) {
        return Err("мир используется запущенной игрой — остановите игру сначала".to_string());
    }
    let backup = backups::delete_world_with_backup(&data_root()?, &instance_id, &world)?;
    backup.ok_or_else(|| "backup was not created".to_string())
}

#[tauri::command]
pub fn open_world_folder(instance_id: String, world: String) -> Result<String, String> {
    let dir = worlds::world_dir_for(&data_root()?, &instance_id, &world)?;
    open_path_in_explorer(&dir)?;
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn game_stats() -> Result<sessions::GameStats, String> {
    sessions::collect_stats(&data_root()?)
}

#[derive(Serialize)]
pub struct DataUsageEntry {
    pub name: String,
    pub bytes: u64,
}

#[derive(Serialize)]
pub struct DataUsage {
    pub total_bytes: u64,
    pub entries: Vec<DataUsageEntry>,
}

/// Real on-disk usage of the portable data directory, per top-level folder.
#[tauri::command]
pub fn data_usage() -> Result<DataUsage, String> {
    let root = data_root()?;
    let mut entries = Vec::new();
    let mut total = 0u64;
    if let Ok(read) = std::fs::read_dir(&root) {
        for entry in read.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let mut bytes = 0u64;
            for item in walkdir::WalkDir::new(entry.path())
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if item.file_type().is_file() {
                    bytes += item.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
            total += bytes;
            entries.push(DataUsageEntry {
                name: entry.file_name().to_string_lossy().to_string(),
                bytes,
            });
        }
    }
    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    Ok(DataUsage { total_bytes: total, entries })
}

// ---------------------------------------------------------------------------
// Stage L16 — local users, system info
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_local_users() -> Result<Vec<crate::users::UserInfo>, String> {
    crate::users::list_users()
}

#[tauri::command]
pub fn needs_user_setup() -> Result<bool, String> {
    crate::users::needs_setup()
}

#[tauri::command]
pub fn current_local_user() -> Result<Option<crate::users::UserInfo>, String> {
    crate::users::current_user()
}

#[tauri::command]
pub fn create_local_user(username: String, password: String) -> Result<crate::users::UserInfo, String> {
    let info = crate::users::create_user(&username, &password)?;
    // First account becomes the active session automatically.
    if crate::users::current_user()?.is_none() {
        let _ = crate::users::switch_user(&info.id);
    }
    info!("create_local_user -> {}", info.username);
    Ok(info)
}

#[tauri::command]
pub fn login_local_user(username: String, password: String) -> Result<crate::users::UserInfo, String> {
    let info = crate::users::login(&username, &password)?;
    info!("login_local_user -> {}", info.username);
    Ok(info)
}

#[tauri::command]
pub fn login_as_guest() -> Result<crate::users::UserInfo, String> {
    let info = crate::users::login_guest()?;
    info!("login_as_guest");
    Ok(info)
}

#[tauri::command]
pub fn logout_local_user() -> Result<(), String> {
    crate::users::logout()?;
    info!("logout_local_user");
    Ok(())
}

#[tauri::command]
pub fn switch_local_user(user_id: String) -> Result<crate::users::UserInfo, String> {
    let info = crate::users::switch_user(&user_id)?;
    info!("switch_local_user -> {}", info.username);
    Ok(info)
}

#[tauri::command]
pub fn change_local_password(
    user_id: String,
    current_password: String,
    new_password: String,
) -> Result<(), String> {
    crate::users::change_password(&user_id, &current_password, &new_password)
}

#[tauri::command]
pub fn delete_local_user(user_id: String, confirm_username: String) -> Result<(), String> {
    crate::users::delete_user(&user_id, &confirm_username)?;
    info!("delete_local_user -> {}", user_id);
    Ok(())
}

#[tauri::command]
pub fn system_info() -> crate::system::SystemInfo {
    crate::system::detect()
}

#[tauri::command]
pub fn recommended_memory_mb() -> u32 {
    crate::system::recommended_memory_mb(&crate::system::detect())
}

// ---------------------------------------------------------------------------
// Stage L16 — mod catalog (standalone), install preview, diagnostics
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn mod_catalog_search(
    query: String,
    minecraft_version: Option<String>,
    loader: Option<String>,
    category: Option<String>,
    sort: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<crate::modrinth::ModrinthSearchResult, String> {
    let client = http_agent();
    let result = crate::modrinth::catalog_search(
        &client,
        &crate::modrinth::CatalogQuery {
            query,
            minecraft_version,
            loader,
            category,
            sort: sort.unwrap_or_else(|| "relevance".to_string()),
            limit: limit.unwrap_or(24),
            offset: offset.unwrap_or(0),
        },
    )?;
    info!("mod_catalog_search -> {} hits", result.hits.len());
    Ok(result)
}

#[tauri::command]
pub fn modrinth_project_versions_all(
    project_id: String,
) -> Result<Vec<crate::modrinth::ModrinthVersion>, String> {
    let client = http_agent();
    crate::modrinth::project_all_versions(&client, &project_id)
}

/// Resolves what `start_mod_install` would download (root + dependencies)
/// without downloading anything — used by the install confirmation dialog.
#[tauri::command]
pub fn mod_install_preview(
    instance_id: String,
    project_id: String,
    version_id: String,
) -> Result<crate::mods::ResolvedInstall, String> {
    let store = instance_store()?;
    let instance = store.get(&instance_id)?;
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
    let client = http_agent();
    let version = crate::modrinth::get_version(&client, &version_id)?;
    crate::mods::resolve_install(&client, &version, &project_id, &version.name, &mc_version, loader_slug)
}

#[tauri::command]
pub fn run_system_diagnostics() -> crate::diagnostics::DiagnosticsReport {
    let data = paths::data_root().unwrap_or_default();
    let user = crate::users::active_user_root().ok();
    crate::diagnostics::system_checks(&data, user.as_deref())
}

#[tauri::command]
pub fn check_world(instance_id: String, world: String) -> Result<crate::diagnostics::DiagnosticsReport, String> {
    let dir = worlds::world_dir_for(&data_root()?, &instance_id, &world)?;
    Ok(crate::diagnostics::world_checks(&dir))
}

/// Saves a diagnostics report as JSON under `data/diagnostics/` and returns
/// the file path. Used by the "Сохранить отчёт" button.
#[tauri::command]
pub fn save_diagnostics_report(report: serde_json::Value) -> Result<String, String> {
    let root = data_root()?;
    let dir = root.join("diagnostics");
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let path = dir.join(format!("report-{stamp}.json"));
    let bytes = serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?;
    fs::write(&path, bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    info!("save_diagnostics_report -> {}", path.display());
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn get_user_settings() -> Result<serde_json::Value, String> {
    let root = crate::users::active_user_root()?;
    Ok(crate::users::load_user_settings(&root))
}

#[tauri::command]
pub fn set_user_settings(settings: serde_json::Value) -> Result<serde_json::Value, String> {
    let root = crate::users::active_user_root()?;
    crate::users::save_user_settings(&root, &settings)?;
    Ok(settings)
}

// ---------------------------------------------------------------------------
// Stage L19 — System Health Center + launcher logs
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn start_health_check(
    manager: tauri::State<'_, crate::health::HealthManager>,
) -> Result<(), String> {
    let root = paths::data_root()?;
    manager.start(root)
}

#[tauri::command]
pub fn health_status(
    manager: tauri::State<'_, crate::health::HealthManager>,
) -> crate::health::HealthStatus {
    manager.status()
}

#[tauri::command]
pub fn cancel_health_check(
    manager: tauri::State<'_, crate::health::HealthManager>,
) -> bool {
    manager.cancel()
}

#[tauri::command]
pub fn list_health_reports() -> Vec<crate::health::HealthReportSummary> {
    let root = paths::data_root().unwrap_or_default();
    crate::health::list_reports(&root)
}

#[tauri::command]
pub fn get_health_report(file: String) -> Result<serde_json::Value, String> {
    let root = paths::data_root()?;
    crate::health::read_report(&root, &file)
}

#[tauri::command]
pub fn list_log_files(
    logs: tauri::State<'_, Option<std::sync::Arc<crate::logging::LogManager>>>,
) -> Vec<crate::logging::LogFileInfo> {
    logs.as_ref()
        .map(|m| m.list_files())
        .unwrap_or_default()
}

#[tauri::command]
pub fn read_launcher_log(
    file: String,
    level: Option<String>,
    component: Option<String>,
    query: Option<String>,
    max_lines: Option<usize>,
    logs: tauri::State<'_, Option<std::sync::Arc<crate::logging::LogManager>>>,
) -> Result<crate::logging::LogReadResult, String> {
    let mgr = logs.as_ref().ok_or_else(|| "logging unavailable".to_string())?;
    let level = level
        .as_deref()
        .and_then(|l| crate::logging::Level::from_str(&l.to_uppercase()));
    mgr.read(
        &file,
        level,
        component.as_deref(),
        query.as_deref(),
        max_lines.unwrap_or(500),
    )
}

#[tauri::command]
pub fn export_launcher_logs(
    logs: tauri::State<'_, Option<std::sync::Arc<crate::logging::LogManager>>>,
) -> Result<String, String> {
    let mgr = logs.as_ref().ok_or_else(|| "logging unavailable".to_string())?;
    let path = mgr.export_zip()?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn frontend_log_event(
    level: String,
    component: Option<String>,
    message: String,
    logs: tauri::State<'_, Option<std::sync::Arc<crate::logging::LogManager>>>,
) {
    if let Some(mgr) = logs.as_ref() {
        let lvl = crate::logging::Level::from_str(&level.to_uppercase())
            .unwrap_or(crate::logging::Level::Info);
        mgr.write(
            crate::logging::LogFile::Frontend,
            lvl,
            component.as_deref().unwrap_or("ui"),
            &message,
        );
    }
}

#[tauri::command]
pub fn open_logs_folder(
    logs: tauri::State<'_, Option<std::sync::Arc<crate::logging::LogManager>>>,
) -> Result<(), String> {
    let mgr = logs.as_ref().ok_or_else(|| "logging unavailable".to_string())?;
    let dir = mgr.dir().to_path_buf();
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("open {}: {e}", dir.display()))?;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        Err("open folder is only supported on Windows".to_string())
    }
}
