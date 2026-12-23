use serde::Serialize;
use tracing::info;

use crate::instances::{
    CreateInstanceInput, DeleteInstanceInput, DuplicateInstanceInput, Instance, InstanceStore,
    RenameInstanceInput, UpdateInstanceSettingsInput,
};
use crate::paths;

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
