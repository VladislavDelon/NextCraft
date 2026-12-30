use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

pub const SCHEMA_VERSION: u32 = 1;
const DEFAULT_MEMORY_MB: u32 = 4096;
const MIN_MEMORY_MB: u32 = 512;
const MAX_MEMORY_MB: u32 = 65536;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GameType {
    MinecraftOriginal,
    NextCraftEngine,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LoaderType {
    Vanilla,
    /// Serialized as "neoforge" to match the frontend contract; "neo_forge"
    /// is accepted as an alias for compatibility with older data files.
    #[serde(rename = "neoforge", alias = "neo_forge")]
    NeoForge,
    Fabric,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstanceStatus {
    NotInstalled,
    InDevelopment,
    Installed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct JavaSettings {
    pub path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MemorySettings {
    pub memory_mb: u32,
    /// "manual" uses `memory_mb`; "auto" lets the launcher pick a safe value
    /// from detected system RAM at launch time.
    #[serde(default = "default_memory_mode")]
    pub mode: String,
}

fn default_memory_mode() -> String {
    "manual".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EngineSettings {
    pub runtime_version: Option<String>,
    pub runtime_path: Option<String>,
    pub user_data_dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Instance {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub game_type: GameType,
    pub minecraft_version: Option<String>,
    pub loader_type: Option<LoaderType>,
    pub loader_version: Option<String>,
    pub status: InstanceStatus,
    pub game_directory: String,
    pub java_settings: Option<JavaSettings>,
    pub memory_settings: MemorySettings,
    pub engine_settings: Option<EngineSettings>,
    pub created_at: String,
    pub updated_at: String,
    /// Active instance used for automatic mod installation and version filtering
    #[serde(default)]
    pub active: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CreateInstanceInput {
    pub name: String,
    pub game_type: GameType,
    pub minecraft_version: Option<String>,
    pub loader_type: Option<LoaderType>,
    pub loader_version: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RenameInstanceInput {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DuplicateInstanceInput {
    pub id: String,
    pub new_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DeleteInstanceInput {
    pub id: String,
    pub confirm_name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct UpdateSettingsPatch {
    pub java_settings: Option<JavaSettings>,
    pub memory_settings: Option<MemorySettings>,
    pub engine_settings: Option<EngineSettings>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UpdateInstanceSettingsInput {
    pub id: String,
    #[serde(default)]
    pub patch: UpdateSettingsPatch,
}

pub struct InstanceStore {
    dir: PathBuf,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn validate_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("instance name must not be empty".to_string());
    }
    if trimmed.chars().count() > 80 {
        return Err("instance name is too long (max 80 characters)".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
    {
        return Err("instance name contains forbidden characters".to_string());
    }
    Ok(trimmed.to_string())
}

fn is_safe_relative_path(value: &str) -> bool {
    if value.trim().is_empty() {
        return false;
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return false;
    }
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
}

fn validate_memory(memory_mb: u32) -> Result<(), String> {
    if !(MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(&memory_mb) {
        return Err(format!(
            "memory_mb must be between {MIN_MEMORY_MB} and {MAX_MEMORY_MB}"
        ));
    }
    Ok(())
}

fn validate_optional_text(value: &Option<String>, field: &str) -> Result<(), String> {
    if let Some(text) = value {
        if text.trim().is_empty() {
            return Err(format!("{field} must not be empty when provided"));
        }
        if text.chars().count() > 512 {
            return Err(format!("{field} is too long"));
        }
    }
    Ok(())
}

fn validate_instance(instance: &Instance) -> Result<(), String> {
    if instance.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "unsupported schema_version {}",
            instance.schema_version
        ));
    }
    Uuid::parse_str(&instance.id).map_err(|_| "instance id is not a valid UUID".to_string())?;
    validate_name(&instance.name)?;
    validate_memory(instance.memory_settings.memory_mb)?;

    match instance.game_type {
        GameType::MinecraftOriginal => {
            if instance.java_settings.is_none() {
                return Err("Minecraft Original requires java_settings".to_string());
            }
            if instance.engine_settings.is_some() {
                return Err("Minecraft Original must not have engine_settings".to_string());
            }
            if instance.game_directory != "minecraft" {
                return Err("Minecraft Original game_directory must be 'minecraft'".to_string());
            }
            if !matches!(
                instance.status,
                InstanceStatus::NotInstalled | InstanceStatus::Installed
            ) {
                return Err("Minecraft Original status must be not_installed or installed".to_string());
            }
            let mc = instance
                .minecraft_version
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "minecraft_version is required".to_string())?;
            let _ = mc;
            let loader = instance
                .loader_type
                .ok_or_else(|| "loader_type is required".to_string())?;
            match loader {
                LoaderType::Vanilla => {
                    if instance.loader_version.is_some() {
                        return Err("loader_version must be empty for vanilla".to_string());
                    }
                }
                LoaderType::NeoForge | LoaderType::Fabric => {
                    let version = instance
                        .loader_version
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| "loader_version is required for this loader".to_string())?;
                    let _ = version;
                }
            }
        }
        GameType::NextCraftEngine => {
            if instance.java_settings.is_some() {
                return Err("NextCraft Engine must not have java_settings".to_string());
            }
            if instance.engine_settings.is_none() {
                return Err("NextCraft Engine requires engine_settings".to_string());
            }
            if instance.game_directory != "nextcraft" {
                return Err("NextCraft Engine game_directory must be 'nextcraft'".to_string());
            }
            if instance.status != InstanceStatus::InDevelopment {
                return Err("NextCraft Engine status must be in_development".to_string());
            }
            if instance.minecraft_version.is_some()
                || instance.loader_type.is_some()
                || instance.loader_version.is_some()
            {
                return Err("NextCraft Engine must not contain Minecraft version/loader fields".to_string());
            }
            if let Some(engine) = &instance.engine_settings {
                if !is_safe_relative_path(&engine.user_data_dir) {
                    return Err("engine user_data_dir must be a safe relative path".to_string());
                }
                validate_optional_text(&engine.runtime_version, "engine runtime_version")?;
                validate_optional_text(&engine.runtime_path, "engine runtime_path")?;
            }
        }
    }

    if let Some(java) = &instance.java_settings {
        validate_optional_text(&java.path, "java path")?;
    }

    Ok(())
}

fn migrate_json(value: Value) -> Result<Value, String> {
    let version = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| "instance.json is missing schema_version".to_string())?;

    if version > SCHEMA_VERSION as u64 {
        return Err(format!("unsupported schema_version {version}"));
    }

    match version {
        1 => Ok(value),
        _ => Err(format!("no migration path for schema_version {version}")),
    }
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|error| format!("failed to write {}: {error}", tmp.display()))?;
    if path.exists() {
        fs::remove_file(path).map_err(|error| format!("failed to replace {}: {error}", path.display()))?;
    }
    fs::rename(&tmp, path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        format!("failed to rename {}: {error}", tmp.display())
    })
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in WalkDir::new(src).follow_links(false) {
        let entry = entry.map_err(|error| format!("failed to walk {}: {error}", src.display()))?;
        let path = entry.path();
        let rel = path
            .strip_prefix(src)
            .map_err(|_| "failed to compute relative path".to_string())?;
        let target = dst.join(rel);
        let file_type = entry.file_type();
        if file_type.is_dir() {
            fs::create_dir_all(&target)
                .map_err(|error| format!("failed to create {}: {error}", target.display()))?;
        } else if file_type.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
            }
            fs::copy(path, &target).map_err(|error| {
                format!("failed to copy {} -> {}: {error}", path.display(), target.display())
            })?;
        } else if file_type.is_symlink() {
            return Err("symbolic links are not supported during instance copy".to_string());
        }
    }
    Ok(())
}

fn game_subdirs(game_type: GameType) -> (&'static str, &'static [&'static str]) {
    match game_type {
        GameType::MinecraftOriginal => (
            "minecraft",
            &[
                "mods",
                "config",
                "saves",
                "resourcepacks",
                "shaderpacks",
                "logs",
                "crash-reports",
            ],
        ),
        GameType::NextCraftEngine => ("nextcraft", &["config", "saves", "logs", "mods"]),
    }
}

impl InstanceStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn ensure_root(&self) -> Result<PathBuf, String> {
        fs::create_dir_all(&self.dir)
            .map_err(|error| format!("failed to create {}: {error}", self.dir.display()))?;
        self.dir
            .canonicalize()
            .map_err(|error| format!("failed to resolve {}: {error}", self.dir.display()))
    }

    fn canonical_root(&self) -> Result<PathBuf, String> {
        self.dir
            .canonicalize()
            .map_err(|_| "instances directory does not exist".to_string())
    }

    fn canonical_id(id: &str) -> Result<String, String> {
        Uuid::parse_str(id)
            .map(|uuid| uuid.to_string())
            .map_err(|_| "instance id must be a valid UUID".to_string())
    }

    pub(crate) fn instance_dir(&self, id: &str) -> Result<PathBuf, String> {
        let canonical_id = Self::canonical_id(id)?;
        let root = self.canonical_root()?;
        let candidate = root.join(&canonical_id);

        if candidate.symlink_metadata().is_ok() {
            let resolved = candidate.canonicalize().map_err(|error| {
                format!("failed to resolve instance directory {}: {error}", candidate.display())
            })?;
            let parent_ok = resolved.parent().map(|parent| parent == root.as_path()).unwrap_or(false);
            let name_ok = resolved
                .file_name()
                .map(|name| name == OsStr::new(&canonical_id))
                .unwrap_or(false);
            if !parent_ok || !name_ok {
                return Err("instance directory escapes instances root".to_string());
            }
            return Ok(resolved);
        }

        Ok(candidate)
    }

    fn read_instance(dir: &Path, expected_id: Option<&str>) -> Result<Instance, String> {
        let path = dir.join("instance.json");
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| format!("failed to parse {}: {error}", path.display()))?;
        let migrated = migrate_json(value)?;
        let instance: Instance = serde_json::from_value(migrated)
            .map_err(|error| format!("failed to decode instance.json: {error}"))?;
        validate_instance(&instance)?;
        if let Some(expected) = expected_id {
            if instance.id != expected {
                return Err("instance.json id does not match directory name".to_string());
            }
        }
        Ok(instance)
    }

    fn write_instance(dir: &Path, instance: &Instance) -> Result<(), String> {
        validate_instance(instance)?;
        fs::create_dir_all(dir)
            .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;
        let bytes = serde_json::to_vec_pretty(instance)
            .map_err(|error| format!("failed to serialize instance: {error}"))?;
        write_atomic(&dir.join("instance.json"), &bytes)
    }

    fn save(&self, instance: &Instance) -> Result<(), String> {
        let dir = self.instance_dir(&instance.id)?;
        Self::write_instance(&dir, instance)
    }

    pub fn list(&self) -> Result<Vec<Instance>, String> {
        if !self.dir.exists() {
            return Ok(Vec::new());
        }
        let mut instances = Vec::new();
        for entry in fs::read_dir(&self.dir)
            .map_err(|error| format!("failed to read {}: {error}", self.dir.display()))?
        {
            let entry = entry.map_err(|error| format!("failed to read dir entry: {error}"))?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                continue;
            };
            if Uuid::parse_str(name).is_err() {
                continue;
            }
            if let Ok(instance) = Self::read_instance(&path, Some(name)) {
                instances.push(instance);
            }
        }
        instances.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(instances)
    }

    pub fn get(&self, id: &str) -> Result<Instance, String> {
        let canonical_id = Self::canonical_id(id)?;
        let dir = self.instance_dir(id)?;
        Self::read_instance(&dir, Some(&canonical_id))
    }

    pub fn set_status(&self, id: &str, status: InstanceStatus) -> Result<Instance, String> {
        let mut instance = self.get(id)?;
        instance.status = status;
        instance.updated_at = now();
        self.save(&instance)?;
        Ok(instance)
    }

    pub fn create(&self, input: CreateInstanceInput) -> Result<Instance, String> {
        let name = validate_name(&input.name)?;
        let id = Uuid::new_v4().to_string();
        let timestamp = now();

        let (game_type, minecraft_version, loader_type, loader_version, status, game_directory, java_settings, engine_settings) =
            match input.game_type {
                GameType::MinecraftOriginal => {
                    if input.minecraft_version.is_none() {
                        return Err("minecraft_version is required for Minecraft Original".to_string());
                    }
                    if input.loader_type.is_none() {
                        return Err("loader_type is required for Minecraft Original".to_string());
                    }
                    let loader = input.loader_type.unwrap();
                    match loader {
                        LoaderType::Vanilla => {
                            if input.loader_version.is_some() {
                                return Err("loader_version must be empty for vanilla".to_string());
                            }
                        }
                        LoaderType::NeoForge | LoaderType::Fabric => {
                            let version = input
                                .loader_version
                                .as_deref()
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .ok_or_else(|| "loader_version is required for this loader".to_string())?;
                            let _ = version;
                        }
                    }
                    (
                        GameType::MinecraftOriginal,
                        input.minecraft_version,
                        Some(loader),
                        input.loader_version,
                        InstanceStatus::NotInstalled,
                        "minecraft".to_string(),
                        Some(JavaSettings { path: None }),
                        None,
                    )
                }
                GameType::NextCraftEngine => {
                    if input.minecraft_version.is_some()
                        || input.loader_type.is_some()
                        || input.loader_version.is_some()
                    {
                        return Err(
                            "NextCraft Engine must not contain Minecraft version/loader fields".to_string(),
                        );
                    }
                    (
                        GameType::NextCraftEngine,
                        None,
                        None,
                        None,
                        InstanceStatus::InDevelopment,
                        "nextcraft".to_string(),
                        None,
                        Some(EngineSettings {
                            runtime_version: None,
                            runtime_path: None,
                            user_data_dir: "nextcraft".to_string(),
                        }),
                    )
                }
            };

        let instance = Instance {
            schema_version: SCHEMA_VERSION,
            id,
            name,
            game_type,
            minecraft_version,
            loader_type,
            loader_version,
            status,
            game_directory,
            java_settings,
            memory_settings: MemorySettings {
                memory_mb: DEFAULT_MEMORY_MB,
                mode: default_memory_mode(),
            },
            engine_settings,
            created_at: timestamp.clone(),
            updated_at: timestamp,
            active: false,
        };

        validate_instance(&instance)?;
        self.ensure_root()?;
        let dir = self.instance_dir(&instance.id)?;
        fs::create_dir_all(&dir)
            .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;

        let (base, subdirs) = game_subdirs(instance.game_type);
        let game_dir = dir.join(base);
        for subdir in subdirs {
            let target = game_dir.join(subdir);
            fs::create_dir_all(&target)
                .map_err(|error| format!("failed to create {}: {error}", target.display()))?;
        }

        Self::write_instance(&dir, &instance)?;
        Ok(instance)
    }

    pub fn rename(&self, input: RenameInstanceInput) -> Result<Instance, String> {
        let name = validate_name(&input.name)?;
        let mut instance = self.get(&input.id)?;
        instance.name = name;
        instance.updated_at = now();
        self.save(&instance)?;
        Ok(instance)
    }

    pub fn duplicate(&self, input: DuplicateInstanceInput) -> Result<Instance, String> {
        let canonical_id = Self::canonical_id(&input.id)?;
        let src_dir = self.instance_dir(&input.id)?;
        let source = Self::read_instance(&src_dir, Some(&canonical_id))?;

        let new_id = Uuid::new_v4().to_string();
        self.ensure_root()?;
        let dst_dir = self.instance_dir(&new_id)?;
        if dst_dir.exists() {
            return Err("duplicate target already exists".to_string());
        }
        copy_dir_all(&src_dir, &dst_dir)?;

        let mut instance = source;
        instance.id = new_id;
        instance.name = match input.new_name {
            Some(name) => validate_name(&name)?,
            None => format!("{} (copy)", instance.name),
        };
        instance.created_at = now();
        instance.updated_at = instance.created_at.clone();

        Self::write_instance(&dst_dir, &instance)?;
        Ok(instance)
    }

    pub fn delete(&self, input: DeleteInstanceInput) -> Result<(), String> {
        let instance = self.get(&input.id)?;
        if input.confirm_name.trim() != instance.name {
            return Err("confirmation name does not match instance name".to_string());
        }
        let dir = self.instance_dir(&input.id)?;
        let resolved = dir
            .canonicalize()
            .map_err(|error| format!("failed to resolve {}: {error}", dir.display()))?;
        let root = self.canonical_root()?;
        if resolved.parent() != Some(root.as_path()) {
            return Err("refusing to delete path outside instances root".to_string());
        }
        fs::remove_dir_all(&resolved)
            .map_err(|error| format!("failed to delete {}: {error}", resolved.display()))?;
        Ok(())
    }

    pub fn update_settings(
        &self,
        input: UpdateInstanceSettingsInput,
    ) -> Result<Instance, String> {
        let mut instance = self.get(&input.id)?;

        if let Some(java_settings) = input.patch.java_settings {
            if instance.game_type != GameType::MinecraftOriginal {
                return Err("java_settings can only be updated for Minecraft Original".to_string());
            }
            instance.java_settings = Some(java_settings);
        }
        if let Some(memory_settings) = input.patch.memory_settings {
            instance.memory_settings = memory_settings;
        }
        if let Some(engine_settings) = input.patch.engine_settings {
            if instance.game_type != GameType::NextCraftEngine {
                return Err("engine_settings can only be updated for NextCraft Engine".to_string());
            }
            instance.engine_settings = Some(engine_settings);
        }

        instance.updated_at = now();
        validate_instance(&instance)?;
        self.save(&instance)?;
        Ok(instance)
    }

    /// Sets the active instance for automatic mod installation.
    /// Only one instance can be active at a time.
    pub fn set_active(&self, id: &str) -> Result<Instance, String> {
        let mut target = self.get(id)?;
        if target.game_type != GameType::MinecraftOriginal {
            return Err("only Minecraft Original instances can be activated".to_string());
        }

        // Deactivate all other instances
        let instances = self.list()?;
        for mut instance in instances {
            if instance.id != id && instance.active {
                instance.active = false;
                instance.updated_at = now();
                let dir = self.instance_dir(&instance.id)?;
                Self::write_instance(&dir, &instance)?;
            }
        }

        // Activate the target instance
        target.active = true;
        target.updated_at = now();
        self.save(&target)?;
        Ok(target)
    }

    /// Gets the currently active instance, if any.
    pub fn get_active(&self) -> Result<Option<Instance>, String> {
        let instances = self.list()?;
        Ok(instances.into_iter().find(|i| i.active))
    }

    /// Deactivates every instance.
    pub fn clear_active(&self) -> Result<(), String> {
        let instances = self.list()?;
        for mut instance in instances {
            if instance.active {
                instance.active = false;
                instance.updated_at = now();
                self.save(&instance)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, InstanceStore) {
        let temp = tempfile::tempdir().expect("tempdir");
        let store = InstanceStore::new(temp.path().join("instances"));
        (temp, store)
    }

    fn original_input(name: &str) -> CreateInstanceInput {
        CreateInstanceInput {
            name: name.to_string(),
            game_type: GameType::MinecraftOriginal,
            minecraft_version: Some("1.21.1".to_string()),
            loader_type: Some(LoaderType::NeoForge),
            loader_version: Some("21.1.238".to_string()),
        }
    }

    fn engine_input(name: &str) -> CreateInstanceInput {
        CreateInstanceInput {
            name: name.to_string(),
            game_type: GameType::NextCraftEngine,
            minecraft_version: None,
            loader_type: None,
            loader_version: None,
        }
    }

    #[test]
    fn creates_original_instance_with_isolated_dirs() {
        let (_temp, store) = store();
        let instance = store.create(original_input("Survival")).expect("create");
        assert_eq!(instance.game_type, GameType::MinecraftOriginal);
        assert_eq!(instance.status, InstanceStatus::NotInstalled);
        assert!(instance.java_settings.is_some());
        assert!(instance.engine_settings.is_none());

        let dir = store.instance_dir(&instance.id).expect("dir");
        for sub in ["mods", "config", "saves", "resourcepacks", "shaderpacks", "logs", "crash-reports"] {
            assert!(dir.join("minecraft").join(sub).is_dir(), "missing {sub}");
        }
        assert!(!dir.join("nextcraft").exists());
        assert!(dir.join("instance.json").is_file());
    }

    #[test]
    fn creates_nextcraft_engine_profile_without_fake_runtime() {
        let (_temp, store) = store();
        let instance = store.create(engine_input("Engine Profile")).expect("create");
        assert_eq!(instance.game_type, GameType::NextCraftEngine);
        assert_eq!(instance.status, InstanceStatus::InDevelopment);
        assert!(instance.engine_settings.is_some());
        assert!(instance.java_settings.is_none());
        assert!(instance.minecraft_version.is_none());

        let engine = instance.engine_settings.expect("engine");
        assert!(engine.runtime_version.is_none());
        assert!(engine.runtime_path.is_none());

        let dir = store.instance_dir(&instance.id).expect("dir");
        for sub in ["config", "saves", "logs", "mods"] {
            assert!(dir.join("nextcraft").join(sub).is_dir(), "missing {sub}");
        }
        assert!(!dir.join("minecraft").exists());
    }

    #[test]
    fn list_get_rename_duplicate_delete_flow() {
        let (_temp, store) = store();
        let first = store.create(original_input("Alpha")).expect("create first");
        let second = store.create(engine_input("Beta")).expect("create second");

        let mut list = store.list().expect("list");
        assert_eq!(list.len(), 2);
        list.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(list[0].name, "Alpha");
        assert_eq!(list[1].name, "Beta");

        let renamed = store
            .rename(RenameInstanceInput {
                id: first.id.clone(),
                name: "Alpha Renamed".to_string(),
            })
            .expect("rename");
        assert_eq!(renamed.id, first.id);
        assert_eq!(renamed.name, "Alpha Renamed");

        let copy = store
            .duplicate(DuplicateInstanceInput {
                id: first.id.clone(),
                new_name: Some("Alpha Copy".to_string()),
            })
            .expect("duplicate");
        assert_ne!(copy.id, first.id);
        assert_eq!(copy.name, "Alpha Copy");

        let first_dir = store.instance_dir(&first.id).expect("first dir");
        let copy_dir = store.instance_dir(&copy.id).expect("copy dir");
        fs::write(first_dir.join("minecraft/mods/marker.txt"), b"first").expect("write marker");
        assert!(!copy_dir.join("minecraft/mods/marker.txt").exists());

        store
            .delete(DeleteInstanceInput {
                id: first.id.clone(),
                confirm_name: "Alpha Renamed".to_string(),
            })
            .expect("delete");
        assert!(!first_dir.exists());
        assert!(copy_dir.exists());
        assert!(store.instance_dir(&second.id).expect("second dir").exists());
        assert!(store.get(&second.id).is_ok());
    }

    #[test]
    fn delete_requires_matching_confirmation_name() {
        let (_temp, store) = store();
        let instance = store.create(original_input("Protected")).expect("create");
        let result = store.delete(DeleteInstanceInput {
            id: instance.id.clone(),
            confirm_name: "Wrong".to_string(),
        });
        assert!(result.is_err());
        assert!(store.get(&instance.id).is_ok());
    }

    #[test]
    fn rejects_invalid_uuids_and_path_traversal() {
        let (_temp, store) = store();
        store.create(original_input("Safe")).expect("create");
        for bad in [
            "../instances",
            "..\\instances",
            "not-a-uuid",
            "C:\\Windows\\System32",
            "\\\\server\\share",
            "00000000-0000-0000-0000-000000000000/../../x",
        ] {
            assert!(store.get(bad).is_err(), "expected error for {bad}");
            assert!(store.instance_dir(bad).is_err(), "expected dir error for {bad}");
        }
    }

    #[test]
    fn rejects_invalid_create_input() {
        let (_temp, store) = store();
        assert!(store
            .create(CreateInstanceInput {
                name: "   ".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(LoaderType::NeoForge),
                loader_version: Some("21.1.238".to_string()),
            })
            .is_err());

        assert!(store
            .create(CreateInstanceInput {
                name: "No Loader Version".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(LoaderType::Fabric),
                loader_version: None,
            })
            .is_err());

        assert!(store
            .create(CreateInstanceInput {
                name: "Fake Engine MC".to_string(),
                game_type: GameType::NextCraftEngine,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: None,
                loader_version: None,
            })
            .is_err());
    }

    #[test]
    fn update_settings_validates_game_type() {
        let (_temp, store) = store();
        let original = store.create(original_input("Original")).expect("create");
        let engine = store.create(engine_input("Engine")).expect("create");

        let updated = store
            .update_settings(UpdateInstanceSettingsInput {
                id: original.id.clone(),
                patch: UpdateSettingsPatch {
                    memory_settings: Some(MemorySettings { memory_mb: 8192, mode: "manual".to_string() }),
                    ..Default::default()
                },
            })
            .expect("update memory");
        assert_eq!(updated.memory_settings.memory_mb, 8192);

        assert!(store
            .update_settings(UpdateInstanceSettingsInput {
                id: original.id.clone(),
                patch: UpdateSettingsPatch {
                    engine_settings: Some(EngineSettings {
                        runtime_version: None,
                        runtime_path: None,
                        user_data_dir: "nextcraft".to_string(),
                    }),
                    ..Default::default()
                },
            })
            .is_err());

        assert!(store
            .update_settings(UpdateInstanceSettingsInput {
                id: engine.id.clone(),
                patch: UpdateSettingsPatch {
                    java_settings: Some(JavaSettings { path: None }),
                    ..Default::default()
                },
            })
            .is_err());
    }

    #[test]
    fn instance_id_is_stable_across_rename() {
        let (_temp, store) = store();
        let instance = store.create(original_input("Stable")).expect("create");
        let renamed = store
            .rename(RenameInstanceInput {
                id: instance.id.clone(),
                name: "Stable Renamed".to_string(),
            })
            .expect("rename");
        assert_eq!(renamed.id, instance.id);
        assert_eq!(store.get(&instance.id).expect("get").id, instance.id);
    }
}
