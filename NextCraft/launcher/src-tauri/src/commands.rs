use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use tracing::{info, warn};

use crate::auth::{AuthManager, AuthStatus, DevicePrompt, MinecraftSession};
use crate::cache::CacheManager;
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
use crate::worlds::{self, CreateWorldInput};
use ureq::Agent;
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn get_data_dir() -> Result<DataDirInfo, String> {
    let (path, exists) = paths::data_root_exists()?;
    let result = DataDirInfo {
        path: path.display().to_string(),
        exists,
    };
    info!("get_data_dir -> {} exists={}", result.path, result.exists);
    Ok(result)
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn legacy_data_info() -> Result<paths::LegacyDataInfo, String> {
    let info = paths::legacy_data_info()?;
    info!("legacy_data_info -> exists={} files={}", info.exists, info.files);
    Ok(info)
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn list_instances(cache: State<CacheManager>) -> Result<Vec<Instance>, String> {
    // Home page is about to show the instances — start warming their
    // launch files into the OS page cache in the background.
    if let (Ok(data), Ok(instances), Ok(java)) =
        (paths::data_root(), paths::instances_dir(), paths::java_dir())
    {
        crate::launch::prewarm_launch_files(data, instances, java);
    }
    let key = "all_instances";
    let json = cache.get_instances(key, || {
        let instances = instance_store()?.list()?;
        serde_json::to_string(&instances).map_err(|e| e.to_string())
    })?;

    let instances: Vec<Instance> = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    info!("list_instances -> {} (cached)", instances.len());
    Ok(instances)
}

#[tauri::command(async)]
pub fn get_instance(id: String) -> Result<Instance, String> {
    let instance = instance_store()?.get(&id)?;
    info!("get_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command(async)]
pub fn create_instance(
    input: CreateInstanceInput,
    cache: State<CacheManager>,
    installs: State<'_, InstallManager>,
) -> Result<Instance, String> {
    let store = instance_store()?;
    let mut instance = store.create(input)?;
    // The user's default memory applies to every new configuration.
    let settings = data_root().map(|root| crate::users::load_user_settings(&root)).unwrap_or_default();
    if let Some(mode) = settings.get("ramMode").and_then(|v| v.as_str()) {
        let mut memory = instance.memory_settings.clone();
        memory.mode = mode.to_string();
        if let Some(mb) = settings.get("ramMb").and_then(|v| v.as_u64()) {
            memory.memory_mb = mb as u32;
        }
        instance = store.update_settings(UpdateInstanceSettingsInput {
            id: instance.id.clone(),
            patch: crate::instances::UpdateSettingsPatch {
                memory_settings: Some(memory),
                ..Default::default()
            },
        })?;
    }
    if installs.is_ready(&instance) {
        instance = store.set_status(&instance.id, crate::instances::InstanceStatus::Installed)?;
    }
    cache.invalidate_instances();
    info!("create_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command(async)]
pub fn rename_instance(input: RenameInstanceInput, cache: State<CacheManager>) -> Result<Instance, String> {
    let instance = instance_store()?.rename(input)?;
    cache.invalidate_instances();
    info!("rename_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command(async)]
pub fn duplicate_instance(input: DuplicateInstanceInput, cache: State<CacheManager>) -> Result<Instance, String> {
    let instance = instance_store()?.duplicate(input)?;
    cache.invalidate_instances();
    info!("duplicate_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command(async)]
pub fn delete_instance(input: DeleteInstanceInput, cache: State<CacheManager>) -> Result<(), String> {
    instance_store()?.delete(input)?;
    cache.invalidate_instances();
    info!("delete_instance -> ok");
    Ok(())
}

#[tauri::command(async)]
pub fn update_instance_settings(input: UpdateInstanceSettingsInput, cache: State<CacheManager>) -> Result<Instance, String> {
    let instance = instance_store()?.update_settings(input)?;
    cache.invalidate_instances();
    info!("update_instance_settings -> {}", instance.id);
    Ok(instance)
}

#[tauri::command(async)]
pub fn set_active_instance(id: String, cache: State<CacheManager>) -> Result<Instance, String> {
    let instance = instance_store()?.set_active(&id)?;
    cache.invalidate_instances();
    info!("set_active_instance -> {} ({})", instance.id, instance.name);
    Ok(instance)
}

#[tauri::command(async)]
pub fn clear_active_instance(cache: State<CacheManager>) -> Result<(), String> {
    instance_store()?.clear_active()?;
    cache.invalidate_instances();
    info!("clear_active_instance -> ok");
    Ok(())
}

#[tauri::command(async)]
pub fn get_active_instance() -> Result<Option<Instance>, String> {
    let instance = instance_store()?.get_active()?;
    match &instance {
        Some(i) => info!("get_active_instance -> {} ({})", i.id, i.name),
        None => info!("get_active_instance -> none"),
    }
    Ok(instance)
}

fn http_agent() -> Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(30))
        .timeout_read(std::time::Duration::from_secs(120))
        .build()
}

#[tauri::command(async)]
pub fn detect_java(mc_version: String, cache: State<CacheManager>) -> Result<Vec<JavaInfo>, String> {
    let key = format!("java_detect_{}", mc_version);
    let json = cache.get_java_info(&key, || {
        let required = java::required_java_major(&mc_version)?;
        let java_dir = paths::java_dir()?;
        let detected = java::detect_java(&java_dir, required);
        serde_json::to_string(&detected).map_err(|e| e.to_string())
    })?;

    let detected: Vec<JavaInfo> = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    info!("detect_java -> {} candidates (cached)", detected.len());
    Ok(detected)
}

#[tauri::command(async)]
pub fn validate_java_path(path: String, mc_version: String) -> Result<JavaInfo, String> {
    let required = java::required_java_major(&mc_version)?;
    java::validate_java_path(&path, required)
}

#[tauri::command(async)]
pub fn remove_java(path: String, cache: State<CacheManager>) -> Result<String, String> {
    cache.invalidate_java();
    let java_bin = std::path::PathBuf::from(path.trim().trim_matches('"'));
    let home = java_bin
        .parent()
        .and_then(|bin| bin.parent())
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "не похоже на путь к bin/java.exe".to_string())?;

    // managed runtime lives under data/java — safe to delete outright
    if home.starts_with(paths::java_dir()?) {
        fs::remove_dir_all(&home)
            .map_err(|e| format!("не удалось удалить {}: {e}", home.display()))?;
        return Ok("Встроенная Java удалена".to_string());
    }

    // system Java — find the registered uninstaller and run it elevated
    match find_uninstall_command(&home) {
        Some(cmdline) => {
            run_elevated(&cmdline)?;
            Ok("Запущен деинсталлятор Java — подтвердите удаление в его окне".to_string())
        }
        None => {
            // no registered uninstaller — portable/zip JDK; delete the folder itself
            match fs::remove_dir_all(&home) {
                Ok(()) => Ok(format!("Удалено {}", home.display())),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    let ps = format!(
                        "powershell -NoProfile -Command Remove-Item -LiteralPath '{}' -Recurse -Force",
                        home.to_string_lossy().replace('\'', "''")
                    );
                    run_elevated(&ps)?;
                    Ok(format!(
                        "Удаление {} запущено — подтвердите в окне UAC",
                        home.display()
                    ))
                }
                Err(e) => Err(format!("не удалось удалить {}: {e}", home.display())),
            }
        }
    }
}

fn reg_query_value(key: &str, value: &str) -> Option<String> {
    let out = crate::procutil::no_window(&mut std::process::Command::new("reg"))
        .args(["query", key, "/v", value])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let line = line.trim();
        if let Some((_, rest)) = line.split_once("REG_SZ") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

fn find_uninstall_command(home: &std::path::Path) -> Option<String> {
    let home_norm = home.to_string_lossy().trim_end_matches('\\').to_lowercase();
    for hive in [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        let out = crate::procutil::no_window(&mut std::process::Command::new("reg"))
            .args(["query", hive, "/s", "/v", "InstallLocation"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut current_key: Option<String> = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("HKEY") {
                current_key = Some(trimmed.to_string());
            } else if trimmed.starts_with("InstallLocation") {
                let val = trimmed
                    .split_once("REG_SZ")
                    .map(|(_, v)| v.trim().trim_end_matches('\\').to_lowercase());
                if val.as_deref() == Some(home_norm.as_str()) {
                    let key = current_key.clone()?;
                    if let Some(uninstall) = reg_query_value(&key, "UninstallString") {
                        return Some(uninstall);
                    }
                }
            }
        }
    }
    None
}

fn run_elevated(cmdline: &str) -> Result<(), String> {
    // UninstallString like `MsiExec.exe /I{GUID}` — /I opens modify UI, /X uninstalls
    let cmdline = cmdline.trim().replace("/I{", "/X{").replace("/i{", "/x{");
    let (exe, args) = cmdline
        .split_once(' ')
        .map(|(e, a)| (e.trim_matches('"').to_string(), a.to_string()))
        .unwrap_or_else(|| (cmdline.clone(), String::new()));
    crate::procutil::no_window(&mut std::process::Command::new("powershell"))
        .args([
            "-NoProfile",
            "-Command",
            &format!(
                "Start-Process -Verb RunAs -FilePath '{}' -ArgumentList '{}'",
                exe.replace('\'', "''"),
                args.replace('\'', "''")
            ),
        ])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ------------------------------------------------------------------ friends

#[tauri::command(async)]
pub fn friends_list() -> Result<Value, String> {
    crate::users::friends_list()
}

#[tauri::command(async)]
pub fn friend_request(login: String) -> Result<(), String> {
    crate::users::friend_request(&login)
}

#[tauri::command(async)]
pub fn friend_accept(login: String) -> Result<(), String> {
    crate::users::friend_accept(&login)
}

#[tauri::command(async)]
pub fn friend_decline(login: String) -> Result<(), String> {
    crate::users::friend_decline(&login)
}

#[tauri::command(async)]
pub fn friend_remove(login: String) -> Result<(), String> {
    crate::users::friend_remove(&login)
}

#[tauri::command(async)]
pub fn friend_invite(login: String, text: String) -> Result<(), String> {
    crate::users::friend_invite(&login, &text)
}

#[tauri::command(async)]
pub fn invites_list() -> Result<Value, String> {
    crate::users::invites_list()
}

// ------------------------------------------------------------------ cape

#[tauri::command(async)]
pub fn set_cape(png: Vec<u8>) -> Result<(), String> {
    crate::users::set_cape(&png)
}

#[tauri::command(async)]
pub fn clear_cape() -> Result<(), String> {
    crate::users::clear_cape()
}

#[tauri::command(async)]
pub fn player_cape() -> Result<Option<Vec<u8>>, String> {
    crate::users::player_cape()
}

#[tauri::command(async)]
pub fn cape_unlocked() -> Result<bool, String> {
    crate::users::cape_unlocked()
}

#[tauri::command(async)]
pub fn unlock_cape() -> Result<(), String> {
    crate::users::unlock_cape()
}

#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn start_minecraft_install(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_minecraft_install(&instance_id)?;
    info!("start_minecraft_install -> job {job_id} for {instance_id}");
    Ok(job_id)
}

#[tauri::command(async)]
pub fn install_status(
    job_id: String,
    manager: State<'_, InstallManager>,
) -> Result<Option<InstallState>, String> {
    Ok(manager.status(&job_id))
}

#[tauri::command(async)]
pub fn install_status_for_instance(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<Option<InstallState>, String> {
    Ok(manager.status_for_instance(&instance_id))
}

#[tauri::command(async)]
pub fn cancel_install(job_id: String, manager: State<'_, InstallManager>) -> Result<bool, String> {
    Ok(manager.cancel(&job_id))
}

#[tauri::command(async)]
pub fn verify_instance(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<VerifyReport, String> {
    manager.verify_instance(&instance_id)
}

#[tauri::command(async)]
pub fn neoforge_versions() -> Result<Vec<String>, String> {
    let client = http_agent();
    let versions = crate::neoforge::list_versions(&client)?;
    info!("neoforge_versions -> {} releases", versions.len());
    Ok(versions)
}

#[tauri::command(async)]
pub fn start_neoforge_install(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_neoforge_install(&instance_id)?;
    info!("start_neoforge_install -> job {job_id} for {instance_id}");
    Ok(job_id)
}

#[tauri::command(async)]
pub fn fabric_loader_versions() -> Result<Vec<String>, String> {
    let client = http_agent();
    let versions = crate::fabric::list_loader_versions(&client)?;
    info!("fabric_loader_versions -> {} releases", versions.len());
    Ok(versions)
}

#[tauri::command(async)]
pub fn start_fabric_install(
    instance_id: String,
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_fabric_install(&instance_id)?;
    info!("start_fabric_install -> job {job_id} for {instance_id}");
    Ok(job_id)
}

#[tauri::command(async)]
pub fn start_java_install(manager: State<'_, InstallManager>) -> Result<String, String> {
    let job_id = manager.start_java_install()?;
    info!("start_java_install -> job {job_id}");
    Ok(job_id)
}

#[tauri::command(async)]
pub fn auth_status(auth: State<'_, AuthManager>) -> AuthStatus {
    auth.status()
}

#[tauri::command(async)]
pub fn begin_microsoft_login(auth: State<'_, AuthManager>) -> Result<DevicePrompt, String> {
    let prompt = auth.begin_device_login()?;
    info!("begin_microsoft_login -> user_code {}", prompt.user_code);
    Ok(prompt)
}

#[tauri::command(async)]
pub fn cancel_microsoft_login(auth: State<'_, AuthManager>) -> bool {
    auth.cancel_device_login()
}

#[tauri::command(async)]
pub fn microsoft_logout(auth: State<'_, AuthManager>) -> Result<(), String> {
    auth.logout()?;
    info!("microsoft_logout -> ok");
    Ok(())
}

/// Opens the Microsoft sign-in page shown by the device-code flow. The URL is
/// taken from the pending prompt stored in the backend, never from the
/// frontend, and is restricted to official Microsoft domains.
#[tauri::command(async)]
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
        crate::procutil::no_window(&mut std::process::Command::new("cmd"))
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

#[tauri::command(async)]
pub fn launch_game(
    instance_id: String,
    world: Option<String>,
    installs: State<'_, InstallManager>,
    launches: State<'_, LaunchManager>,
    auth: State<'_, AuthManager>,
) -> Result<LaunchInfo, String> {
    // A profile that already passed full integrity verification skips the
    // heavyweight report — launch()'s own check_installed still guards the
    // actual spawn, this report exists to catch breakage early.
    if !installs.is_verified(&instance_id) {
        let report = installs.verify_instance(&instance_id)?;
        if !report.ok {
            return Err(format!(
                "installed files failed verification (missing={}, corrupt={}); reinstall Minecraft",
                report.missing, report.corrupt
            ));
        }
    }
    let session = match auth.session() {
        Ok(session) => session,
        Err(error) => {
            // Offline-режим: Minecraft Original запускается без
            // Microsoft-аккаунта — локальное имя (guest.json),
            // офлайн-UUID, userType=legacy. Это НЕ подделка токенов:
            // клиент получает честную legacy-сессию, как в offline-mode
            // у MultiMC/Prism. Работают одиночная игра и локальные
            // миры; Realms и онлайн-сервера с проверкой лицензии —
            // нет (клиент сам ответит ошибкой).
            let name = crate::guest::get_profile().name;
            warn!(
                "launch_game -> Microsoft session unavailable ({error}); \
                 falling back to offline mode"
            );
            MinecraftSession::offline(&name)
        }
    };
    let info = launches
        .launch(&instance_id, &session, world.as_deref())
        .map_err(|error| {
            warn!("launch_game -> launch failed for {instance_id}: {error}");
            error
        })?;
    info!("launch_game -> pid {} for {}", info.pid, instance_id);
    Ok(info)
}

#[tauri::command(async)]
pub fn game_status(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Option<GameStatus> {
    launches.status(&instance_id)
}

#[tauri::command(async)]
pub fn stop_game(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Result<bool, String> {
    let stopped = launches.stop(&instance_id)?;
    info!("stop_game -> {} for {}", stopped, instance_id);
    Ok(stopped)
}

#[tauri::command(async)]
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
        crate::procutil::no_window(&mut std::process::Command::new("cmd"))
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

#[tauri::command(async)]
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
#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn modrinth_project(id: String) -> Result<crate::modrinth::ModrinthProject, String> {
    let client = http_agent();
    crate::modrinth::get_project(&client, &id)
}

#[tauri::command(async)]
pub fn modrinth_project_versions(
    project_id: String,
    minecraft_version: String,
    loader: String,
) -> Result<Vec<crate::modrinth::ModrinthVersion>, String> {
    let client = http_agent();
    crate::modrinth::project_versions(&client, &project_id, &minecraft_version, &loader)
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn start_bulk_mod_install(
    instance_id: String,
    mods: Vec<(String, String)>, // (project_id, version_id)
    manager: State<'_, InstallManager>,
) -> Result<String, String> {
    let job_id = manager.start_bulk_mod_install(&instance_id, &mods)?;
    info!("start_bulk_mod_install -> job {job_id} for {instance_id} with {} mods", mods.len());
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

#[tauri::command(async)]
pub fn list_instance_mods(instance_id: String) -> Result<Vec<InstalledMod>, String> {
    let root = data_root()?;
    let store = instance_store()?;
    let instance = store.get(&instance_id)?;
    let mods = mods::list_mods(&root, &instance)?;
    info!("list_instance_mods -> {} mods for {}", mods.len(), instance_id);
    Ok(mods)
}

#[tauri::command(async)]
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

#[tauri::command(async)]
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
#[tauri::command(async)]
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
    #[serde(default)]
    pub category: crate::modpacks::ModpackCategory,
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

#[tauri::command(async)]
pub fn list_modpacks() -> Result<Vec<modpacks::ModpackSummary>, String> {
    let packs = modpacks::list_modpacks(&data_root()?)?;
    info!("list_modpacks -> {} packs", packs.len());
    Ok(packs)
}

#[tauri::command(async)]
pub fn get_modpack(id: String) -> Result<Modpack, String> {
    modpacks::get_modpack(&data_root()?, &id)
}

#[tauri::command(async)]
pub fn create_modpack(input: CreateModpackInput) -> Result<Modpack, String> {
    let pack = modpacks::create_modpack(
        &data_root()?,
        &input.name,
        &input.description,
        &input.minecraft_version,
        input.loader_type,
        input.loader_version,
        input.category,
    )?;
    info!("create_modpack -> {} ({})", pack.id, pack.name);
    Ok(pack)
}

#[tauri::command(async)]
pub fn rename_modpack(input: RenameModpackInput) -> Result<Modpack, String> {
    modpacks::rename_modpack(&data_root()?, &input.id, &input.name)
}

#[tauri::command(async)]
pub fn delete_modpack(id: String) -> Result<(), String> {
    modpacks::delete_modpack(&data_root()?, &id)
}

#[tauri::command(async)]
pub fn add_modpack_mod(input: ModpackModInput) -> Result<Modpack, String> {
    let client = http_agent();
    modpacks::add_modrinth_version(&client, &data_root()?, &input.modpack_id, &input.version_id)
}

#[tauri::command(async)]
pub fn remove_modpack_file(input: ModpackFileInput) -> Result<Modpack, String> {
    modpacks::remove_modpack_file(&data_root()?, &input.modpack_id, &input.path)
}

/// Imports an `.mrpack` (or plain zip with `modrinth.index.json`) into the
/// modpack store. Returns the created modpack.
#[tauri::command(async)]
pub fn import_modpack(path: String) -> Result<Modpack, String> {
    let pack = modpacks::import_mrpack(&data_root()?, std::path::Path::new(&path))?;
    info!("import_modpack -> {} ({}) from {}", pack.id, pack.name, path);
    Ok(pack)
}

/// Exports a modpack to `dest` (usually picked via the save dialog). When
/// `dest` is empty the file lands in `data/modpacks/exports/<name>.mrpack`.
#[tauri::command(async)]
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

#[tauri::command(async)]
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
#[tauri::command(async)]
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

/// Searches the public Modrinth modpack catalog — the «Каталог» section in
/// «Моды и сборки». `loader` is a Modrinth loader slug ("neoforge"/"fabric");
/// "any" or an empty value disables the loader filter.
#[tauri::command(async)]
pub fn modpack_catalog_search(
    query: String,
    minecraft_version: Option<String>,
    loader: Option<String>,
    sort: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<crate::modrinth::ModrinthSearchResult, String> {
    let client = http_agent();
    let result = crate::modrinth::catalog_search(
        &client,
        &crate::modrinth::CatalogQuery {
            project_type: "modpack",
            query,
            minecraft_version: minecraft_version
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty() && v != "any"),
            loader: loader
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty() && l != "any"),
            category: None,
            sort: sort.unwrap_or_else(|| "relevance".to_string()),
            limit: limit.unwrap_or(24),
            offset: offset.unwrap_or(0),
        },
    )?;
    info!("modpack_catalog_search -> {} hits", result.hits.len());
    Ok(result)
}

/// Downloads a Modrinth modpack (.mrpack) and imports it into the local
/// modpack store. Picks the newest version compatible with the given
/// Minecraft version and loader slug; falls back to the newest version
/// overall when either filter is empty.
#[tauri::command(async)]
pub fn download_modrinth_modpack(
    project_id: String,
    minecraft_version: Option<String>,
    loader: Option<String>,
) -> Result<Modpack, String> {
    let client = http_agent();
    let mc = minecraft_version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty() && *v != "any");
    let loader_slug = loader
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "any");
    let versions = match (mc, loader_slug) {
        (Some(mc), Some(loader)) => {
            crate::modrinth::project_versions(&client, &project_id, mc, loader)?
        }
        _ => crate::modrinth::project_all_versions(&client, &project_id)?,
    };
    let version = versions
        .into_iter()
        .next()
        .ok_or_else(|| "no compatible modpack version found".to_string())?;
    let file = version
        .files
        .iter()
        .find(|f| f.filename.ends_with(".mrpack"))
        .or(version.files.first())
        .ok_or_else(|| "modpack version has no files".to_string())?;
    if !crate::modrinth::is_allowed_download_url(&file.url) {
        return Err(format!("download url is not on the allowlist: {}", file.url));
    }
    let root = data_root()?;
    let dir = root.join("modpacks").join("downloads");
    fs::create_dir_all(&dir)
        .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;
    let name = file.filename.replace(['/', '\\'], "_");
    let dest = dir.join(format!("{}-{name}", version.id));
    let sha1 = file
        .hashes
        .as_ref()
        .and_then(|hashes| hashes.sha1.clone())
        .unwrap_or_default();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    crate::download::download_to_path(
        &client,
        &file.url,
        &dest,
        &sha1,
        file.size.unwrap_or(0),
        &cancel,
        &|_| {},
    )?;
    let pack = modpacks::import_mrpack(&root, &dest)?;
    info!(
        "download_modrinth_modpack -> {} ({}) version {}",
        pack.id, pack.name, version.version_number
    );
    Ok(pack)
}

/// Opens the newest crash report for the instance, if one exists.
#[tauri::command(async)]
pub fn read_game_log(
    instance_id: String,
    launches: State<'_, LaunchManager>,
) -> Result<String, String> {
    launches.read_game_log(&instance_id)
}

#[tauri::command(async)]
pub fn read_crash_report(
    instance_id: String,
    name: String,
    launches: State<'_, LaunchManager>,
) -> Result<String, String> {
    launches.read_crash_report(&instance_id, &name)
}

#[derive(serde::Serialize)]
pub struct MusicTrack {
    file: String,
    name: String,
}

const MUSIC_EXTS: [&str; 6] = ["mp3", "ogg", "wav", "m4a", "flac", "opus"];

fn music_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(root) = crate::paths::data_root() {
        dirs.push(root.join("music"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("music"));
        }
    }
    dirs
}

fn music_ext_ok(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| MUSIC_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Background-music files from `data/music` (and `music` next to the exe).
#[tauri::command(async)]
pub fn music_list() -> Vec<MusicTrack> {
    let mut tracks: Vec<MusicTrack> = Vec::new();
    for dir in music_dirs() {
        let _ = std::fs::create_dir_all(&dir);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || !music_ext_ok(&path) {
                continue;
            }
            let file = entry.file_name().to_string_lossy().to_string();
            if tracks.iter().any(|t| t.file == file) {
                continue;
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| file.clone());
            tracks.push(MusicTrack { file, name });
        }
    }
    tracks.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    tracks
}

/// Raw bytes of one music file (the frontend plays it from a Blob).
#[tauri::command(async)]
pub fn music_read(file: String) -> Result<tauri::ipc::Response, String> {
    if file.contains(['/', '\\']) || file.contains("..") {
        return Err("недопустимое имя файла".to_string());
    }
    for dir in music_dirs() {
        let path = dir.join(&file);
        if path.is_file() && music_ext_ok(&path) {
            let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if len > 80 * 1024 * 1024 {
                return Err("файл больше 80 МБ".to_string());
            }
            return std::fs::read(&path)
                .map(tauri::ipc::Response::new)
                .map_err(|e| format!("не удалось прочитать файл: {e}"));
        }
    }
    Err("файл не найден".to_string())
}

#[tauri::command(async)]
pub fn open_music_folder() -> Result<(), String> {
    let dir = crate::paths::data_root()?.join("music");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_path_in_explorer(&dir)
}

/// Phonk mode flag, persisted next to `data/` so `extras::apply_menu` picks it
/// up at launch without asking the frontend.
#[tauri::command(async)]
pub fn set_phonk(enabled: bool) -> Result<(), String> {
    let flag = crate::paths::data_root()?.join("phonk.flag");
    if enabled {
        std::fs::write(&flag, b"on").map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(&flag) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[tauri::command(async)]
pub fn get_phonk() -> Result<bool, String> {
    Ok(crate::paths::data_root()?.join("phonk.flag").is_file())
}

#[tauri::command(async)]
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
        crate::procutil::no_window(&mut std::process::Command::new("cmd"))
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
// Guest profile
// ---------------------------------------------------------------------------

#[tauri::command(async)]
pub fn guest_profile() -> crate::guest::GuestProfile {
    crate::guest::get_profile()
}

#[tauri::command(async)]
pub fn set_guest_name(name: String) -> Result<crate::guest::GuestProfile, String> {
    let profile = crate::guest::set_name(&name)?;
    info!("set_guest_name -> {}", profile.name);
    Ok(profile)
}

// ---------------------------------------------------------------------------
// Stage L15 — worlds, backups, statistics
// ---------------------------------------------------------------------------

use crate::{backups, sessions};

fn world_in_use(launches: &LaunchManager, instance_id: &str) -> bool {
    launches
        .status(instance_id)
        .map(|status| status.running)
        .unwrap_or(false)
}

#[tauri::command(async)]
pub fn list_worlds(instance_id: Option<String>) -> Result<Vec<worlds::WorldInfo>, String> {
    worlds::list_worlds(&data_root()?, instance_id.as_deref())
}

#[tauri::command(async)]
pub fn world_cover(instance_id: String, world: String) -> Result<Option<String>, String> {
    worlds::world_cover(&data_root()?, &instance_id, &world)
}

#[tauri::command(async)]
pub fn rename_world(
    instance_id: String,
    world: String,
    name: String,
) -> Result<String, String> {
    worlds::rename_world_display(&data_root()?, &instance_id, &world, &name)
}

#[tauri::command(async)]
pub fn world_backups(
    instance_id: String,
    world: String,
) -> Result<Vec<worlds::WorldBackup>, String> {
    backups::list_backups(&data_root()?, &instance_id, &world)
}

#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn delete_world_backup(
    instance_id: String,
    world: String,
    file_name: String,
) -> Result<(), String> {
    backups::delete_backup(&data_root()?, &instance_id, &world, &file_name)
}

/// Deletes a world. A verified ZIP backup is created first (mandatory —
/// deletion fails if the backup cannot be created).
#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn create_world(input: CreateWorldInput) -> Result<worlds::WorldInfo, String> {
    let world = worlds::create_world(&data_root()?, input)?;
    info!("create_world -> {} in instance {}", world.world, world.instance_id);
    Ok(world)
}

/// Imports a world (`kind` = "world") or the folders of a modpack
/// (`kind` = "pack") from a folder or zip into the configuration.
#[tauri::command(async)]
pub fn import_into_instance(
    instance_id: String,
    path: String,
    kind: String,
) -> Result<crate::importer::ImportReport, String> {
    let root = data_root()?;
    let source = std::path::Path::new(&path);
    let report = match kind.as_str() {
        "world" => crate::importer::import_world(&root, &instance_id, source)?,
        "pack" => crate::importer::import_pack(&root, &instance_id, source)?,
        _ => return Err("unknown import kind".to_string()),
    };
    info!("import_into_instance -> {kind} '{}' ({} files) into {instance_id}", report.name, report.files);
    Ok(report)
}

/// Opens a Modrinth page in the browser; links inside the app window do
/// nothing on their own.
/// Custom UI click sound: `click.<ext>` inside `<data>/sounds/` or
/// `<exe_dir>/sounds/`. Returns a data URL, `None` when absent — the
/// frontend then falls back to the built-in click.
#[tauri::command]
pub fn click_sound() -> Option<String> {
    const FILES: [(&str, &str); 4] = [
        ("mp3", "audio/mpeg"),
        ("wav", "audio/wav"),
        ("ogg", "audio/ogg"),
        ("m4a", "audio/mp4"),
    ];
    let mut dirs = Vec::new();
    if let Ok(root) = crate::paths::data_root() {
        dirs.push(root.join("sounds"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("sounds"));
        }
    }
    for dir in dirs {
        for (ext, mime) in FILES {
            let file = dir.join(format!("click.{ext}"));
            if file.is_file() {
                if let Ok(bytes) = std::fs::read(&file) {
                    if !bytes.is_empty() && bytes.len() <= 4 * 1024 * 1024 {
                        return Some(format!(
                            "data:{mime};base64,{}",
                            crate::worlds::base64_encode(&bytes)
                        ));
                    }
                }
            }
        }
    }
    None
}

#[tauri::command(async)]
pub fn open_url(url: String) -> Result<(), String> {
    let safe = (url.starts_with("https://modrinth.com/")
        || url.starts_with(crate::remote::SITE_URL))
        && url.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:".contains(c));
    if !safe {
        return Err("эту ссылку открыть нельзя".to_string());
    }
    #[cfg(windows)]
    {
        crate::procutil::no_window(&mut std::process::Command::new("cmd"))
            .args(["/c", "start", "", &url])
            .spawn()
            .map_err(|error| format!("failed to open browser: {error}"))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|error| format!("failed to open browser: {error}"))?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn open_world_folder(instance_id: String, world: String) -> Result<String, String> {
    let dir = worlds::world_dir_for(&data_root()?, &instance_id, &world)?;
    open_path_in_explorer(&dir)?;
    Ok(dir.display().to_string())
}

#[tauri::command(async)]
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
#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn list_local_users() -> Result<Vec<crate::users::UserInfo>, String> {
    crate::users::list_users()
}

#[tauri::command(async)]
pub fn needs_user_setup() -> Result<bool, String> {
    crate::users::needs_setup()
}

#[tauri::command(async)]
pub fn current_local_user() -> Result<Option<crate::users::UserInfo>, String> {
    crate::users::current_user()
}

#[tauri::command(async)]
pub fn create_local_user(username: String, password: String) -> Result<crate::users::UserInfo, String> {
    let info = crate::users::register_account(&username, &password)?;
    // First account becomes the active session automatically.
    if crate::users::current_user()?.is_none() {
        let _ = crate::users::switch_user(&info.id);
    }
    info!("create_local_user -> {}", info.username);
    Ok(info)
}

#[tauri::command(async)]
pub fn login_local_user(username: String, password: String) -> Result<crate::users::UserInfo, String> {
    let info = crate::users::login_account(&username, &password)?;
    info!("login_local_user -> {}", info.username);
    Ok(info)
}

#[tauri::command(async)]
pub fn set_skin_model(user_id: String, model: String) -> Result<crate::users::UserInfo, String> {
    let info = crate::users::set_skin_model(&user_id, &model)?;
    info!("set_skin_model -> {} {}", info.username, info.skin_model);
    Ok(info)
}

#[tauri::command(async)]
pub fn login_as_guest() -> Result<crate::users::UserInfo, String> {
    let info = crate::users::login_guest()?;
    info!("login_as_guest");
    Ok(info)
}

#[tauri::command(async)]
pub fn logout_local_user() -> Result<(), String> {
    crate::users::logout()?;
    info!("logout_local_user");
    Ok(())
}

#[tauri::command(async)]
pub fn switch_local_user(user_id: String) -> Result<crate::users::UserInfo, String> {
    let info = crate::users::switch_user(&user_id)?;
    info!("switch_local_user -> {}", info.username);
    Ok(info)
}

#[tauri::command(async)]
pub fn change_local_password(
    user_id: String,
    current_password: String,
    new_password: String,
) -> Result<(), String> {
    crate::users::change_password(&user_id, &current_password, &new_password)
}

#[tauri::command(async)]
pub fn rename_local_user(
    user_id: String,
    password: String,
    new_username: String,
) -> Result<crate::users::UserInfo, String> {
    crate::users::rename_user(&user_id, &password, &new_username)
}

fn packs_dir(
    instance_id: &str,
    kind: &str,
    launches: &LaunchManager,
) -> Result<std::path::PathBuf, String> {
    if !["resourcepacks", "shaderpacks"].contains(&kind) {
        return Err("неизвестный тип набора".to_string());
    }
    let dir = launches.game_dir_path(instance_id)?.join(kind);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    Ok(dir)
}

#[tauri::command(async)]
pub fn list_resource_packs(
    instance_id: String,
    kind: String,
    launches: State<'_, LaunchManager>,
) -> Result<Vec<String>, String> {
    let dir = packs_dir(&instance_id, &kind, &launches)?;
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    Ok(names)
}

#[tauri::command(async)]
pub async fn search_resource_packs(
    kind: String,
    query: String,
    minecraft_version: Option<String>,
) -> Result<crate::modrinth::ModrinthSearchResult, String> {
    let query = crate::modrinth::CatalogQuery {
        project_type: if kind == "shaderpacks" { "shader" } else { "resourcepack" },
        query,
        minecraft_version,
        loader: None,
        category: None,
        sort: "downloads".to_string(),
        limit: 30,
        offset: 0,
    };
    crate::modrinth::catalog_search(&crate::extras::agent(30), &query)
}

#[tauri::command(async)]
pub async fn install_resource_pack(
    instance_id: String,
    project_id: String,
    kind: String,
    launches: State<'_, LaunchManager>,
    installs: State<'_, InstallManager>,
) -> Result<String, String> {
    let dir = packs_dir(&instance_id, &kind, &launches)?;
    let instance = instance_store()?.get(&instance_id)?;
    let mc_version = instance.minecraft_version.clone().ok_or("instance has no minecraft_version")?;
    let agent = crate::extras::agent(300);
    if kind != "shaderpacks" {
        // Resource packs use the pseudo-loader "minecraft" on Modrinth.
        return crate::extras::install_pack(&agent, &dir, &project_id, &mc_version, "minecraft");
    }
    let loader = instance
        .loader_type
        .and_then(crate::modrinth::loader_slug)
        .ok_or("шейдерам нужна сборка на NeoForge или Fabric")?;
    let file = crate::extras::install_pack(&agent, &dir, &project_id, &mc_version, "iris")?;
    // Shaders are drawn by the Iris mod: add it when the build lacks it.
    let iris = crate::modrinth::get_project(&agent, "iris")?.id;
    let mods_dir = mods::mods_dir(&data_root()?, &instance)?;
    if !crate::extras::installed_projects(&agent, &mods_dir)?.contains_key(&iris) {
        let version = crate::modrinth::latest_compatible_version(&agent, &iris, &mc_version, loader)?
            .ok_or_else(|| format!("нет Iris под Minecraft {mc_version}"))?;
        installs.start_mod_install(&instance_id, &iris, &version.id)?;
    }
    Ok(file)
}

/// Downloads required libraries that installed mods are missing.
#[tauri::command(async)]
pub async fn repair_mods(instance_id: String) -> Result<Vec<String>, String> {
    let root = data_root()?;
    let instance = instance_store()?.get(&instance_id)?;
    let loader = instance.loader_type.and_then(crate::modrinth::loader_slug);
    let (Some(loader), Some(mc_version)) = (loader, instance.minecraft_version.clone()) else {
        return Ok(Vec::new());
    };
    let dir = mods::mods_dir(&root, &instance)?;
    let local_ids: Vec<String> = mods::list_mods(&root, &instance)?
        .into_iter()
        .filter(|m| m.enabled)
        .filter_map(|m| m.mod_id)
        .collect();
    let added = crate::extras::repair_dependencies(
        &crate::extras::agent(120),
        &dir,
        &mc_version,
        loader,
        &local_ids,
    )?;
    mods::record_installed(&root, &instance.id, &added)?;
    info!("repair_mods -> {} added for {}", added.len(), instance.id);
    Ok(added.into_iter().map(|(file, _, _)| file).collect())
}

/// Enabled mods of a configuration: folder, mod ids and titles by file name.
fn installed_mod_context(
    instance_id: &str,
) -> Result<(std::path::PathBuf, Vec<String>, std::collections::HashMap<String, String>), String> {
    let root = data_root()?;
    let instance = instance_store()?.get(instance_id)?;
    let list = mods::list_mods(&root, &instance)?;
    let ids = list.iter().filter(|m| m.enabled).filter_map(|m| m.mod_id.clone()).collect();
    let titles = list.into_iter().map(|m| (m.file_name, m.title)).collect();
    Ok((mods::mods_dir(&root, &instance)?, ids, titles))
}

/// Why installing this version may break the configuration; empty when no
/// known conflict exists.
#[tauri::command(async)]
pub async fn check_mod_conflicts(
    instance_id: String,
    project_id: String,
    version_id: String,
) -> Result<Vec<String>, String> {
    let (dir, ids, titles) = installed_mod_context(&instance_id)?;
    let agent = crate::extras::agent(60);
    let version = crate::modrinth::get_version(&agent, &version_id)?;
    crate::extras::find_conflicts(&agent, &dir, &project_id, &version, &ids, &titles)
}

#[tauri::command(async)]
pub async fn installed_mod_categories(
    instance_id: String,
) -> Result<std::collections::HashMap<String, Vec<String>>, String> {
    let (dir, _, _) = installed_mod_context(&instance_id)?;
    crate::extras::installed_categories(&crate::extras::agent(60), &dir)
}

/// State of one Modrinth project in a configuration, `None` when absent.
#[tauri::command]
pub async fn installed_mod(
    instance_id: String,
    project_id: String,
    slug: String,
) -> Result<Option<crate::extras::InstalledState>, String> {
    let root = data_root()?;
    let instance = instance_store()?.get(&instance_id)?;
    let local: Vec<(String, bool)> = mods::list_mods(&root, &instance)?
        .into_iter()
        .filter_map(|m| Some((m.mod_id?, m.enabled)))
        .collect();
    let dir = mods::mods_dir(&root, &instance)?;
    Ok(crate::extras::find_installed(&crate::extras::agent(30), &dir, &project_id, &slug, &local))
}

/// Skins are per account (`users/<id>/skin.png`): that's the file the game and
/// the account sync use. The pre-per-user `data/skin.png` is adopted once.
fn user_skin_path() -> Result<std::path::PathBuf, String> {
    let path = crate::extras::skin_path(&crate::users::active_user_root()?);
    if !path.exists() {
        let legacy = crate::extras::skin_path(&data_root()?);
        if legacy != path && legacy.is_file() {
            if std::fs::rename(&legacy, &path).is_err() {
                let _ = std::fs::copy(&legacy, &path);
            }
            let _ = std::fs::remove_file(&legacy);
        }
    }
    Ok(path)
}

#[tauri::command(async)]
pub fn set_player_skin(png: Vec<u8>) -> Result<(), String> {
    if png.len() > 100_000 || !png.starts_with(b"\x89PNG") {
        return Err("скин должен быть PNG-файлом".to_string());
    }
    let path = user_skin_path()?;
    if std::fs::read(&path).ok().as_deref() == Some(png.as_slice()) {
        return Ok(());
    }
    std::fs::write(&path, png).map_err(|e| format!("write skin: {e}"))?;
    crate::users::on_skin_image_changed();
    Ok(())
}

/// The skin file of the active user, for the preview on the site/account pages.
#[tauri::command(async)]
pub fn player_skin() -> Option<Vec<u8>> {
    std::fs::read(user_skin_path().ok()?).ok()
}

/// Pushes pending account data (skin image, playtime) and pulls server-side
/// changes for the active online account. Returns `true` when the server
/// replaced the local skin file.
#[tauri::command(async)]
pub fn sync_account() -> bool {
    crate::users::sync_account_data()
}

#[tauri::command(async)]
pub fn add_resource_pack(
    instance_id: String,
    source: String,
    kind: String,
    launches: State<'_, LaunchManager>,
) -> Result<(), String> {
    let source = std::path::PathBuf::from(source);
    let is_zip = source.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let name = source.file_name().filter(|_| is_zip && source.is_file());
    let name = name.ok_or_else(|| "ресурспак должен быть .zip файлом".to_string())?;
    let target = packs_dir(&instance_id, &kind, &launches)?.join(name);
    if target.exists() {
        return Err("такой ресурспак уже добавлен".to_string());
    }
    std::fs::copy(&source, &target).map_err(|e| format!("copy resource pack: {e}"))?;
    Ok(())
}

#[tauri::command(async)]
pub fn delete_resource_pack(
    instance_id: String,
    file_name: String,
    kind: String,
    launches: State<'_, LaunchManager>,
) -> Result<(), String> {
    if std::path::Path::new(&file_name).file_name().and_then(|n| n.to_str()) != Some(&file_name) {
        return Err("некорректное имя файла".to_string());
    }
    let path = packs_dir(&instance_id, &kind, &launches)?.join(&file_name);
    if !path.is_file() {
        return Err("это не файл — удалите папку вручную".to_string());
    }
    std::fs::remove_file(&path).map_err(|e| format!("delete resource pack: {e}"))
}

#[tauri::command(async)]
pub fn open_resource_packs_folder(
    instance_id: String,
    kind: String,
    launches: State<'_, LaunchManager>,
) -> Result<(), String> {
    open_path_in_explorer(&packs_dir(&instance_id, &kind, &launches)?)
}

#[tauri::command(async)]
pub fn delete_local_user(user_id: String, confirm_username: String) -> Result<(), String> {
    crate::users::delete_user(&user_id, &confirm_username)?;
    info!("delete_local_user -> {}", user_id);
    Ok(())
}

#[tauri::command(async)]
pub fn delete_account_everywhere(user_id: String, password: String) -> Result<(), String> {
    crate::users::delete_account_everywhere(&user_id, &password)?;
    info!("delete_account_everywhere -> {}", user_id);
    Ok(())
}

#[tauri::command(async)]
pub fn system_info() -> crate::system::SystemInfo {
    crate::system::detect()
}

#[tauri::command(async)]
pub fn recommended_memory_mb() -> u32 {
    crate::system::recommended_memory_mb(&crate::system::detect())
}

// ---------------------------------------------------------------------------
// Stage L16 — mod catalog (standalone), install preview, diagnostics
// ---------------------------------------------------------------------------

#[tauri::command(async)]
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
            project_type: "mod",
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

#[tauri::command(async)]
pub fn modrinth_project_versions_all(
    project_id: String,
) -> Result<Vec<crate::modrinth::ModrinthVersion>, String> {
    let client = http_agent();
    crate::modrinth::project_all_versions(&client, &project_id)
}

/// Resolves what `start_mod_install` would download (root + dependencies)
/// without downloading anything — used by the install confirmation dialog.
#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn run_system_diagnostics() -> crate::diagnostics::DiagnosticsReport {
    let data = paths::data_root().unwrap_or_default();
    let user = crate::users::active_user_root().ok();
    crate::diagnostics::system_checks(&data, user.as_deref())
}

#[tauri::command(async)]
pub fn check_world(instance_id: String, world: String) -> Result<crate::diagnostics::DiagnosticsReport, String> {
    let dir = worlds::world_dir_for(&data_root()?, &instance_id, &world)?;
    Ok(crate::diagnostics::world_checks(&dir))
}

/// Saves a diagnostics report as JSON under `data/diagnostics/` and returns
/// the file path. Used by the "Сохранить отчёт" button.
#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn get_user_settings() -> Result<serde_json::Value, String> {
    let root = crate::users::active_user_root()?;
    Ok(crate::users::load_user_settings(&root))
}

#[tauri::command(async)]
pub fn set_user_settings(settings: serde_json::Value) -> Result<serde_json::Value, String> {
    let root = crate::users::active_user_root()?;
    crate::users::save_user_settings(&root, &settings)?;
    Ok(settings)
}

// ---------------------------------------------------------------------------
// Активная версия Minecraft и инстанс для установки модов
// ---------------------------------------------------------------------------

#[tauri::command(async)]
pub fn set_active_minecraft_version(version: String) -> Result<(), String> {
    let root = crate::users::active_user_root()?;
    let mut settings = crate::users::load_user_settings(&root);
    settings["active_minecraft_version"] = serde_json::json!(version);
    crate::users::save_user_settings(&root, &settings)?;
    Ok(())
}

#[tauri::command(async)]
pub fn get_active_minecraft_version() -> Result<Option<String>, String> {
    let root = crate::users::active_user_root()?;
    let settings = crate::users::load_user_settings(&root);
    Ok(settings["active_minecraft_version"].as_str().map(|s| s.to_string()))
}

// ---------------------------------------------------------------------------
// Stage L19 — System Health Center + launcher logs
// ---------------------------------------------------------------------------

#[tauri::command(async)]
pub fn start_health_check(
    manager: tauri::State<'_, crate::health::HealthManager>,
) -> Result<(), String> {
    let root = paths::data_root()?;
    manager.start(root)
}

#[tauri::command(async)]
pub fn health_status(
    manager: tauri::State<'_, crate::health::HealthManager>,
) -> crate::health::HealthStatus {
    manager.status()
}

#[tauri::command(async)]
pub fn cancel_health_check(
    manager: tauri::State<'_, crate::health::HealthManager>,
) -> bool {
    manager.cancel()
}

#[tauri::command(async)]
pub fn list_health_reports() -> Vec<crate::health::HealthReportSummary> {
    let root = paths::data_root().unwrap_or_default();
    crate::health::list_reports(&root)
}

#[tauri::command(async)]
pub fn get_health_report(file: String) -> Result<serde_json::Value, String> {
    let root = paths::data_root()?;
    crate::health::read_report(&root, &file)
}

#[tauri::command(async)]
pub fn list_log_files(
    logs: tauri::State<'_, Option<std::sync::Arc<crate::logging::LogManager>>>,
) -> Vec<crate::logging::LogFileInfo> {
    logs.as_ref()
        .map(|m| m.list_files())
        .unwrap_or_default()
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn export_launcher_logs(
    logs: tauri::State<'_, Option<std::sync::Arc<crate::logging::LogManager>>>,
) -> Result<String, String> {
    let mgr = logs.as_ref().ok_or_else(|| "logging unavailable".to_string())?;
    let path = mgr.export_zip()?;
    Ok(path.display().to_string())
}

#[tauri::command(async)]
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

#[tauri::command(async)]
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
