//! Modpack ("сборки") management: named collections of modpack files stored
//! under `data/modpacks/<id>/`, mrpack (Modrinth pack) import/export, and the
//! file-level install plan applied to an instance's game directory.

use crate::download;
use crate::instances::{GameType, Instance, InstanceStore, LoaderType};
use crate::installer::safe_join;
use crate::modrinth::{self, ModrinthHashes, ModrinthVersion};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const SCHEMA_VERSION: u32 = 1;
const INDEX_NAME: &str = "modrinth.index.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModpackDownload {
    pub url: String,
    #[serde(default)]
    pub hashes: Option<ModrinthHashes>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModpackFile {
    /// Path relative to the instance game directory, e.g. `mods/foo.jar`.
    pub path: String,
    #[serde(default)]
    pub hashes: Option<ModrinthHashes>,
    #[serde(default)]
    pub size: Option<u64>,
    /// mrpack env: "client" | "server" | "required". None means both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// True when the pack marks the file as needing manual download
    /// (downloads list is empty).
    #[serde(default)]
    pub required_manual: bool,
    #[serde(default)]
    pub downloads: Vec<ModpackDownload>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModpackCategory {
    #[default]
    Vanilla,
    Fantasy,
    Industrial,
    Hardcore,
    Adventure,
    Technology,
    Magic,
    Exploration,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Modpack {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub minecraft_version: String,
    pub loader_type: LoaderType,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub files: Vec<ModpackFile>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    /// Category for filtering modpacks
    #[serde(default)]
    pub category: ModpackCategory,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub minecraft_version: String,
    pub loader_type: LoaderType,
    pub loader_version: Option<String>,
    pub file_count: usize,
    pub updated_at: String,
    pub category: ModpackCategory,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn modpacks_dir(data_root: &Path) -> Result<PathBuf, String> {
    let dir = data_root.join("modpacks");
    fs::create_dir_all(&dir)
        .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;
    Ok(dir)
}

fn modpack_dir(data_root: &Path, id: &str) -> Result<PathBuf, String> {
    let canonical = Uuid::parse_str(id)
        .map(|uuid| uuid.to_string())
        .map_err(|_| "modpack id must be a valid UUID".to_string())?;
    Ok(modpacks_dir(data_root)?.join(canonical))
}

fn manifest_path(data_root: &Path, id: &str) -> Result<PathBuf, String> {
    Ok(modpack_dir(data_root, id)?.join("modpack.json"))
}

fn load_modpack(data_root: &Path, id: &str) -> Result<Modpack, String> {
    let path = manifest_path(data_root, id)?;
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("failed to parse modpack.json: {error}"))
}

fn save_modpack(data_root: &Path, modpack: &Modpack) -> Result<(), String> {
    let dir = modpack_dir(data_root, &modpack.id)?;
    fs::create_dir_all(&dir)
        .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;
    let mut copy = modpack.clone();
    copy.updated_at = now();
    let bytes = serde_json::to_vec_pretty(&copy)
        .map_err(|error| format!("failed to serialize modpack: {error}"))?;
    let path = dir.join("modpack.json");
    crate::instances::write_atomic(&path, &bytes)
}

fn validate_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return Err("modpack name must be 1-80 characters".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
    {
        return Err("modpack name contains forbidden characters".to_string());
    }
    Ok(trimmed.to_string())
}

/// Rejects absolute paths and any `..`/prefix components — the same contract
/// the mrpack spec requires for file paths.
fn validate_pack_path(rel: &str) -> Result<PathBuf, String> {
    let normalized = rel.replace('\\', "/");
    let path = Path::new(&normalized);
    if normalized.is_empty()
        || path.is_absolute()
        || normalized.contains(':')
        || !path
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(format!("unsafe modpack file path: {rel}"));
    }
    Ok(path.to_path_buf())
}

/// Whether a modpack file applies to a Minecraft client install.
fn applies_to_client(file: &ModpackFile) -> bool {
    !matches!(file.env.as_deref(), Some("server"))
}

// ---------------------------------------------------------------------------
// CRUD
// ---------------------------------------------------------------------------

pub fn list_modpacks(data_root: &Path) -> Result<Vec<ModpackSummary>, String> {
    let dir = modpacks_dir(data_root)?;
    let mut packs = Vec::new();
    for entry in fs::read_dir(&dir)
        .map_err(|error| format!("failed to read {}: {error}", dir.display()))?
    {
        let entry = entry.map_err(|error| format!("failed to read dir entry: {error}"))?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(id) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if Uuid::parse_str(id).is_err() {
            continue;
        }
        if let Ok(pack) = load_modpack(data_root, id) {
            packs.push(ModpackSummary {
                id: pack.id,
                name: pack.name,
                description: pack.description,
                minecraft_version: pack.minecraft_version,
                loader_type: pack.loader_type,
                loader_version: pack.loader_version,
                file_count: pack.files.len(),
                updated_at: pack.updated_at,
                category: pack.category,
            });
        }
    }
    packs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(packs)
}

pub fn get_modpack(data_root: &Path, id: &str) -> Result<Modpack, String> {
    load_modpack(data_root, id)
}

pub fn create_modpack(
    data_root: &Path,
    name: &str,
    description: &str,
    minecraft_version: &str,
    loader_type: LoaderType,
    loader_version: Option<String>,
    category: ModpackCategory,
) -> Result<Modpack, String> {
    let name = validate_name(name)?;
    if minecraft_version.trim().is_empty() {
        return Err("minecraft_version is required".to_string());
    }
    if loader_type == LoaderType::Vanilla {
        return Err("modpacks require a mod loader (NeoForge or Fabric)".to_string());
    }
    let timestamp = now();
    let pack = Modpack {
        schema_version: SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        name,
        description: description.trim().chars().take(500).collect(),
        minecraft_version: minecraft_version.trim().to_string(),
        loader_type,
        loader_version: loader_version
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()),
        files: Vec::new(),
        created_at: timestamp.clone(),
        updated_at: timestamp,
        category,
    };
    save_modpack(data_root, &pack)?;
    Ok(pack)
}

pub fn rename_modpack(data_root: &Path, id: &str, name: &str) -> Result<Modpack, String> {
    let mut pack = load_modpack(data_root, id)?;
    pack.name = validate_name(name)?;
    save_modpack(data_root, &pack)?;
    Ok(pack)
}

pub fn delete_modpack(data_root: &Path, id: &str) -> Result<(), String> {
    let dir = modpack_dir(data_root, id)?;
    if dir.exists() {
        fs::remove_dir_all(&dir)
            .map_err(|error| format!("failed to delete {}: {error}", dir.display()))?;
    }
    Ok(())
}

/// Adds every downloadable file of a Modrinth version to the pack under
/// `mods/<filename>` (or the pack file path for non-mod files).
pub fn add_modrinth_version(
    agent: &ureq::Agent,
    data_root: &Path,
    modpack_id: &str,
    version_id: &str,
) -> Result<Modpack, String> {
    let mut pack = load_modpack(data_root, modpack_id)?;
    let version: ModrinthVersion = modrinth::get_version(agent, version_id)?;
    let loader_slug = modrinth::loader_slug(pack.loader_type)
        .ok_or_else(|| "modpack loader is not supported".to_string())?;
    if !version.game_versions.iter().any(|v| v == &pack.minecraft_version)
        || !version.loaders.iter().any(|l| l == loader_slug)
    {
        return Err(format!(
            "version {} is not compatible with {} / {}",
            version.version_number, pack.minecraft_version, loader_slug
        ));
    }
    let existing: HashMap<String, ()> = pack
        .files
        .iter()
        .map(|f| (f.path.clone(), ()))
        .collect();
    for file in &version.files {
        if file.filename.is_empty() {
            continue;
        }
        let rel = format!("mods/{}", file.filename);
        if existing.contains_key(&rel) {
            continue;
        }
        let downloads = if file.url.is_empty() {
            Vec::new()
        } else {
            vec![ModpackDownload {
                url: file.url.clone(),
                hashes: file.hashes.clone(),
                size: file.size,
            }]
        };
        pack.files.push(ModpackFile {
            path: rel,
            hashes: file.hashes.clone(),
            size: file.size,
            env: None,
            required_manual: downloads.is_empty(),
            downloads,
        });
    }
    save_modpack(data_root, &pack)?;
    Ok(pack)
}

pub fn remove_modpack_file(data_root: &Path, id: &str, path: &str) -> Result<Modpack, String> {
    validate_pack_path(path)?;
    let mut pack = load_modpack(data_root, id)?;
    let before = pack.files.len();
    pack.files.retain(|f| f.path != path);
    if pack.files.len() == before {
        return Err(format!("file not found in modpack: {path}"));
    }
    save_modpack(data_root, &pack)?;
    Ok(pack)
}

// ---------------------------------------------------------------------------
// mrpack import / export
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct MrpackIndex {
    format_version: u32,
    game: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    version_id: Option<String>,
    #[serde(default)]
    dependencies: HashMap<String, String>,
    #[serde(default)]
    files: Vec<MrpackIndexFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrpackIndexFile {
    path: String,
    #[serde(default)]
    hashes: Option<ModrinthHashes>,
    #[serde(default)]
    env: Option<serde_json::Value>,
    #[serde(default)]
    downloads: Vec<MrpackIndexDownload>,
    #[serde(default)]
    file_size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct MrpackIndexDownload {
    url: String,
    #[serde(default)]
    hashes: Option<ModrinthHashes>,
    #[serde(default)]
    file_size: Option<u64>,
}

fn env_to_string(value: Option<&serde_json::Value>) -> Option<String> {
    match value {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Object(map)) => {
            // mrpack env can be {"client": "required", "server": "optional"}
            // in newer drafts; the stable format uses a plain string.
            map.get("client")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .or_else(|| map.get("server").and_then(|v| v.as_str()).map(str::to_string))
        }
        _ => None,
    }
}

/// Reads `modrinth.index.json` plus `overrides/` out of an mrpack zip without
/// touching the filesystem outside the modpack store.
pub fn import_mrpack(data_root: &Path, archive_path: &Path) -> Result<Modpack, String> {
    let file = fs::File::open(archive_path)
        .map_err(|error| format!("failed to open {}: {error}", archive_path.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| format!("failed to read mrpack {}: {error}", archive_path.display()))?;

    let mut index_text = None;
    let mut overrides: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|error| format!("failed to read zip entry {i}: {error}"))?;
        let name = entry.name().replace('\\', "/");
        if name == INDEX_NAME {
            let mut text = String::new();
            entry
                .read_to_string(&mut text)
                .map_err(|error| format!("failed to read {INDEX_NAME}: {error}"))?;
            index_text = Some(text);
        } else if let Some(rest) = name.strip_prefix("overrides/") {
            if rest.is_empty() || entry.is_dir() {
                continue;
            }
            let rel = validate_pack_path(rest)
                .map_err(|e| format!("unsafe override path in mrpack: {e}"))?;
            let mut data = Vec::new();
            entry
                .read_to_end(&mut data)
                .map_err(|error| format!("failed to read override {name}: {error}"))?;
            overrides.push((rel.to_string_lossy().replace('\\', "/"), data));
        }
    }
    let index_text = index_text.ok_or_else(|| {
        format!("{} is not a Modrinth pack: missing {INDEX_NAME}", archive_path.display())
    })?;
    let index: MrpackIndex = serde_json::from_str(&index_text)
        .map_err(|error| format!("failed to parse {INDEX_NAME}: {error}"))?;
    if index.format_version != 1 {
        return Err(format!(
            "unsupported mrpack formatVersion {} (only 1 is supported)",
            index.format_version
        ));
    }

    // Loader resolution: explicit dependencies win; otherwise infer from file
    // contents is impossible here, so we require a known loader key.
    let loader_type = if index.dependencies.contains_key("fabric-loader")
        || index.dependencies.contains_key("quilt-loader")
    {
        LoaderType::Fabric
    } else if index.dependencies.contains_key("neoforge")
        || index.dependencies.contains_key("forge")
    {
        LoaderType::NeoForge
    } else {
        return Err(
            "mrpack does not declare a supported loader (fabric-loader/neoforge)".to_string(),
        );
    };
    let loader_version = index
        .dependencies
        .get("fabric-loader")
        .or_else(|| index.dependencies.get("neoforge"))
        .or_else(|| index.dependencies.get("forge"))
        .cloned();
    let minecraft_version = index
        .dependencies
        .get("minecraft")
        .cloned()
        .ok_or_else(|| "mrpack does not declare a minecraft dependency".to_string())?;

    let mut files = Vec::new();
    for f in index.files {
        let rel = validate_pack_path(&f.path)?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let downloads: Vec<ModpackDownload> = f
            .downloads
            .into_iter()
            .filter(|d| modrinth::is_allowed_download_url(&d.url))
            .map(|d| ModpackDownload {
                url: d.url,
                hashes: d.hashes,
                size: d.file_size,
            })
            .collect();
        files.push(ModpackFile {
            path: rel_str,
            hashes: f.hashes,
            size: f.file_size,
            env: env_to_string(f.env.as_ref()),
            required_manual: downloads.is_empty(),
            downloads,
        });
    }

    let timestamp = now();
    let name = if index.name.trim().is_empty() {
        archive_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("imported-modpack")
            .to_string()
    } else {
        index.name.trim().chars().take(80).collect()
    };
    let pack = Modpack {
        schema_version: SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        name,
        description: index.summary.unwrap_or_default(),
        minecraft_version,
        loader_type,
        loader_version,
        files,
        created_at: timestamp.clone(),
        updated_at: timestamp,
        category: ModpackCategory::default(),
    };

    let dir = modpack_dir(data_root, &pack.id)?;
    let overrides_dir = dir.join("overrides");
    fs::create_dir_all(&overrides_dir)
        .map_err(|error| format!("failed to create {}: {error}", overrides_dir.display()))?;
    for (rel, data) in &overrides {
        let target = safe_join(&overrides_dir, rel)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
        }
        fs::write(&target, data)
            .map_err(|error| format!("failed to write {}: {error}", target.display()))?;
    }
    save_modpack(data_root, &pack)?;
    Ok(pack)
}

/// Serializes a modpack back into the official mrpack layout so it can be
/// imported by other launchers (and by us on another machine).
pub fn export_mrpack(data_root: &Path, id: &str, dest: &Path) -> Result<PathBuf, String> {
    let pack = load_modpack(data_root, id)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }
    let file = fs::File::create(dest)
        .map_err(|error| format!("failed to create {}: {error}", dest.display()))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    let loader_key = match pack.loader_type {
        LoaderType::Fabric => "fabric-loader",
        LoaderType::NeoForge => "neoforge",
        LoaderType::Vanilla => return Err("vanilla modpacks cannot be exported".to_string()),
    };
    let index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": pack.id,
        "name": pack.name,
        "summary": pack.description,
        "files": pack.files.iter().map(|f| serde_json::json!({
            "path": f.path,
            "hashes": f.hashes,
            "env": f.env,
            "downloads": f.downloads.iter().map(|d| serde_json::json!({
                "url": d.url,
                "hashes": d.hashes,
                "fileSize": d.size,
            })).collect::<Vec<_>>(),
            "fileSize": f.size,
        })).collect::<Vec<_>>(),
        "dependencies": {
            "minecraft": pack.minecraft_version,
            loader_key: pack.loader_version.clone().unwrap_or_default(),
        }
    });
    zip.start_file(INDEX_NAME, options)
        .map_err(|error| format!("failed to write mrpack index: {error}"))?;
    zip.write_all(serde_json::to_string_pretty(&index).unwrap_or_default().as_bytes())
        .map_err(|error| format!("failed to write mrpack index: {error}"))?;

    // Include override files stored next to the manifest.
    let overrides_dir = modpack_dir(data_root, &pack.id)?.join("overrides");
    if overrides_dir.is_dir() {
        for entry in walkdir::WalkDir::new(&overrides_dir).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(&overrides_dir)
                .map_err(|_| "failed to relativize override".to_string())?;
            let rel_str = format!("overrides/{}", rel.to_string_lossy().replace('\\', "/"));
            validate_pack_path(&rel_str)?;
            zip.start_file(&rel_str, options)
                .map_err(|error| format!("failed to add {} to mrpack: {error}", rel_str))?;
            let mut input = fs::File::open(entry.path())
                .map_err(|error| format!("failed to open {}: {error}", entry.path().display()))?;
            std::io::copy(&mut input, &mut zip)
                .map_err(|error| format!("failed to write {} to mrpack: {error}", rel_str))?;
        }
    }

    zip.finish()
        .map_err(|error| format!("failed to finalize mrpack: {error}"))?;
    Ok(dest.to_path_buf())
}

// ---------------------------------------------------------------------------
// Install planning / execution helpers (used by installer jobs)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackInstallPlan {
    pub files: Vec<ModpackFile>,
    pub manual_files: Vec<String>,
    pub warnings: Vec<String>,
}

/// Validates that `instance` can receive this modpack and returns the files
/// that apply to a Minecraft client.
pub fn plan_install(
    data_root: &Path,
    instance: &Instance,
    modpack_id: &str,
) -> Result<ModpackInstallPlan, String> {
    let pack = load_modpack(data_root, modpack_id)?;
    if instance.game_type != GameType::MinecraftOriginal {
        return Err("modpacks can only be installed into Minecraft Original profiles".to_string());
    }
    if instance.loader_type != Some(pack.loader_type) {
        return Err(format!(
            "modpack loader {:?} does not match instance loader {:?}",
            pack.loader_type, instance.loader_type
        ));
    }
    if instance
        .minecraft_version
        .as_deref()
        .map(str::trim)
        != Some(pack.minecraft_version.as_str())
    {
        return Err(format!(
            "modpack targets Minecraft {} but instance uses {}",
            pack.minecraft_version,
            instance.minecraft_version.as_deref().unwrap_or("?")
        ));
    }
    let mut manual = Vec::new();
    let mut warnings = Vec::new();
    let files: Vec<ModpackFile> = pack
        .files
        .iter()
        .filter(|f| applies_to_client(f))
        .cloned()
        .collect();
    for file in &files {
        validate_pack_path(&file.path)?;
        if file.required_manual || file.downloads.is_empty() {
            manual.push(file.path.clone());
            warnings.push(format!("{} requires manual download", file.path));
        } else if file
            .downloads
            .iter()
            .all(|d| !modrinth::is_allowed_download_url(&d.url))
        {
            return Err(format!(
                "modpack file {} has no allowed download URL",
                file.path
            ));
        }
    }
    Ok(ModpackInstallPlan { files, manual_files: manual, warnings })
}

fn sha512_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;
    let mut hasher = Sha512::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn verify_file_hashes(path: &Path, hashes: &Option<ModrinthHashes>, size: Option<u64>) -> bool {
    if let Some(expected_size) = size {
        if path.metadata().map(|m| m.len() != expected_size).unwrap_or(true) {
            return false;
        }
    }
    if let Some(h) = hashes {
        if let Some(sha512) = &h.sha512 {
            return sha512_file(path)
                .map(|actual| actual.eq_ignore_ascii_case(sha512))
                .unwrap_or(false);
        }
        if let Some(sha1) = &h.sha1 {
            return download::verify_file(path, sha1, size.unwrap_or(u64::MAX));
        }
    }
    true
}

/// Downloads every planned file into the instance game directory. Existing
/// files that already match the declared hashes are kept; mismatches are
/// backed up under `data/backups/` before being replaced. Manual-download
/// files are skipped and reported.
pub fn install_files(
    agent: &ureq::Agent,
    data_root: &Path,
    store: &InstanceStore,
    instance: &Instance,
    plan: &ModpackInstallPlan,
    backup_tag: &str,
    cancel: &std::sync::atomic::AtomicBool,
    on_progress: &dyn Fn(usize, usize, &str),
) -> Result<Vec<String>, String> {
    let game_dir = store
        .instance_dir(&instance.id)?
        .join(instance.game_directory.as_str());
    fs::create_dir_all(&game_dir)
        .map_err(|error| format!("failed to create {}: {error}", game_dir.display()))?;
    let backups_dir = data_root.join("backups").join(format!(
        "modpack-{backup_tag}-{}",
        instance.id
    ));

    let mut installed = Vec::new();
    let total = plan.files.len();
    for (index, file) in plan.files.iter().enumerate() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        let rel = validate_pack_path(&file.path)?;
        let dest = safe_join(&game_dir, &rel.to_string_lossy())?;
        on_progress(index, total, &file.path);

        // Already satisfied?
        if dest.exists() && verify_file_hashes(&dest, &file.hashes, file.size) {
            installed.push(file.path.clone());
            continue;
        }
        if file.required_manual || file.downloads.is_empty() {
            continue; // reported via plan.manual_files
        }
        let download = file
            .downloads
            .iter()
            .find(|d| modrinth::is_allowed_download_url(&d.url))
            .ok_or_else(|| format!("no allowed download URL for {}", file.path))?;

        // Backup the file we are about to replace.
        if dest.exists() {
            let backup_rel = rel.clone();
            let backup_dest = safe_join(&backups_dir, &backup_rel.to_string_lossy())?;
            if let Some(parent) = backup_dest.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!("failed to create {}: {error}", parent.display())
                })?;
            }
            fs::copy(&dest, &backup_dest).map_err(|error| {
                format!(
                    "failed to back up {} -> {}: {error}",
                    dest.display(),
                    backup_dest.display()
                )
            })?;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
        }
        let mut tmp_os = dest.as_os_str().to_os_string();
        tmp_os.push(".part");
        let tmp = PathBuf::from(tmp_os);
        download::download_to_path_no_hash(agent, &download.url, &tmp, cancel, &|_| {})?;
        if !verify_file_hashes(&tmp, &file.hashes, file.size.or(download.size)) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("hash verification failed for {}", file.path));
        }
        if dest.exists() {
            fs::remove_file(&dest)
                .map_err(|error| format!("failed to replace {}: {error}", dest.display()))?;
        }
        fs::rename(&tmp, &dest).map_err(|error| {
            format!("failed to move {} -> {}: {error}", tmp.display(), dest.display())
        })?;
        installed.push(file.path.clone());
    }
    Ok(installed)
}

/// Copies override files from the modpack store into the instance game dir.
/// Called by the install job after `install_files`.
pub fn install_overrides(
    data_root: &Path,
    store: &InstanceStore,
    instance: &Instance,
    modpack_id: &str,
) -> Result<usize, String> {
    let source = modpack_dir(data_root, modpack_id)?.join("overrides");
    if !source.is_dir() {
        return Ok(0);
    }
    let game_dir = store
        .instance_dir(&instance.id)?
        .join(instance.game_directory.as_str());
    let mut copied = 0usize;
    for entry in walkdir::WalkDir::new(&source).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(&source)
            .map_err(|_| "failed to relativize override".to_string())?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let dest = safe_join(&game_dir, &rel_str)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
        }
        fs::copy(entry.path(), &dest).map_err(|error| {
            format!(
                "failed to copy override {} -> {}: {error}",
                entry.path().display(),
                dest.display()
            )
        })?;
        copied += 1;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::{CreateInstanceInput, GameType, LoaderType};
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn instance(dir: &Path, loader: LoaderType) -> Instance {
        let store = InstanceStore::new(dir.join("instances"));
        store
            .create(CreateInstanceInput {
                name: "Pack Target".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(loader),
                loader_version: Some(match loader {
                    LoaderType::Fabric => "0.20.1",
                    LoaderType::NeoForge => "21.1.268",
                    LoaderType::Vanilla => "",
                }
                .to_string()),
            })
            .unwrap()
    }

    #[test]
    fn pack_path_validation_blocks_traversal() {
        assert!(validate_pack_path("mods/foo.jar").is_ok());
        assert!(validate_pack_path("config/../evil").is_err());
        assert!(validate_pack_path("../evil.jar").is_err());
        assert!(validate_pack_path("/abs/path").is_err());
        assert!(validate_pack_path("C:/win/path").is_err());
        assert!(validate_pack_path("a\\..\\b").is_err());
    }

    #[test]
    fn create_list_add_remove_modpack() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let pack = create_modpack(
            &root,
            "Test Pack",
            "desc",
            "1.21.1",
            LoaderType::Fabric,
            Some("0.20.1".to_string()),
            ModpackCategory::Vanilla,
        )
        .unwrap();
        assert_eq!(pack.loader_type, LoaderType::Fabric);
        assert_eq!(list_modpacks(&root).unwrap().len(), 1);

        let updated = remove_modpack_file(&root, &pack.id, "mods/x.jar").unwrap_err();
        assert!(updated.contains("not found"));

        delete_modpack(&root, &pack.id).unwrap();
        assert!(list_modpacks(&root).unwrap().is_empty());
    }

    #[test]
    fn vanilla_modpack_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        assert!(create_modpack(&root, "x", "", "1.21.1", LoaderType::Vanilla, None, ModpackCategory::Vanilla).is_err());
    }

    fn write_test_mrpack(path: &Path) {
        let file = fs::File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        let index = serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "name": "Imported Pack",
            "summary": "test pack",
            "dependencies": {"minecraft": "1.21.1", "fabric-loader": "0.20.1"},
            "files": [
                {"path": "mods/example.jar", "fileSize": 4,
                 "downloads": [{"url": "https://cdn.modrinth.com/data/x/example.jar",
                                 "fileSize": 4}]},
                {"path": "options.txt", "env": "client",
                 "downloads": [{"url": "https://cdn.modrinth.com/data/x/options.txt",
                                 "fileSize": 3}]}
            ]
        });
        zip.start_file(INDEX_NAME, options).unwrap();
        zip.write_all(serde_json::to_string(&index).unwrap().as_bytes()).unwrap();
        zip.start_file("overrides/config/test.json", options).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn mrpack_import_export_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let mrpack = temp.path().join("test.mrpack");
        write_test_mrpack(&mrpack);

        let pack = import_mrpack(&root, &mrpack).unwrap();
        assert_eq!(pack.name, "Imported Pack");
        assert_eq!(pack.loader_type, LoaderType::Fabric);
        assert_eq!(pack.minecraft_version, "1.21.1");
        assert_eq!(pack.loader_version.as_deref(), Some("0.20.1"));
        assert_eq!(pack.files.len(), 2);
        assert!(pack.files.iter().any(|f| f.path == "mods/example.jar"));
        // Override extracted into the store.
        assert!(modpack_dir(&root, &pack.id)
            .unwrap()
            .join("overrides/config/test.json")
            .exists());

        // Export and re-import.
        let exported = temp.path().join("exported.mrpack");
        export_mrpack(&root, &pack.id, &exported).unwrap();
        let reimported = import_mrpack(&root, &exported).unwrap();
        assert_eq!(reimported.files.len(), pack.files.len());
        assert!(reimported
            .files
            .iter()
            .any(|f| f.path == "mods/example.jar"));
    }

    #[test]
    fn mrpack_rejects_bad_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        // Not a zip at all.
        let bad = temp.path().join("bad.mrpack");
        fs::write(&bad, b"not a zip").unwrap();
        assert!(import_mrpack(&root, &bad).is_err());

        // Zip without index.
        let no_index = temp.path().join("noindex.mrpack");
        {
            let file = fs::File::create(&no_index).unwrap();
            let mut zip = ZipWriter::new(file);
            zip.start_file("readme.txt", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"hi").unwrap();
            zip.finish().unwrap();
        }
        assert!(import_mrpack(&root, &no_index).is_err());
    }

    #[test]
    fn plan_install_enforces_compat() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let pack = create_modpack(&root, "P", "", "1.21.1", LoaderType::Fabric, None, ModpackCategory::Vanilla).unwrap();
        // Fabric instance is compatible.
        let fabric = instance(temp.path(), LoaderType::Fabric);
        let plan = plan_install(&root, &fabric, &pack.id).unwrap();
        assert!(plan.files.is_empty());
        // NeoForge instance is not.
        let neoforge = instance(temp.path(), LoaderType::NeoForge);
        assert!(plan_install(&root, &neoforge, &pack.id).is_err());
    }

    #[test]
    fn install_files_skips_hash_verified_existing() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let pack = create_modpack(&root, "P", "", "1.21.1", LoaderType::Fabric, None, ModpackCategory::Vanilla).unwrap();
        // Inject a file entry whose content already exists in the game dir.
        let inst = instance(temp.path(), LoaderType::Fabric);
        let game_dir = InstanceStore::new(temp.path().join("instances"))
            .instance_dir(&inst.id)
            .unwrap()
            .join("minecraft");
        fs::create_dir_all(game_dir.join("mods")).unwrap();
        fs::write(game_dir.join("mods/present.jar"), b"data").unwrap();

        let mut loaded = load_modpack(&root, &pack.id).unwrap();
        loaded.files.push(ModpackFile {
            path: "mods/present.jar".to_string(),
            hashes: Some(ModrinthHashes {
                sha1: Some(crate::download::sha1_file(&game_dir.join("mods/present.jar")).unwrap()),
                sha512: None,
                sha256: None,
            }),
            size: Some(4),
            env: None,
            required_manual: false,
            downloads: vec![ModpackDownload {
                url: "https://cdn.modrinth.com/data/x/present.jar".to_string(),
                hashes: None,
                size: Some(4),
            }],
        });
        save_modpack(&root, &loaded).unwrap();

        let plan = plan_install(&root, &inst, &pack.id).unwrap();
        let store = InstanceStore::new(temp.path().join("instances"));
        let agent = ureq::Agent::new();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        // File already matches hashes -> installed without any network call.
        let installed = install_files(
            &agent,
            &root,
            &store,
            &inst,
            &plan,
            "test",
            &cancel,
            &|_, _, _| {},
        )
        .unwrap();
        assert_eq!(installed, vec!["mods/present.jar".to_string()]);
    }
}
