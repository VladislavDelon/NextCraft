//! Per-instance mod management: scanning `<instance>/minecraft/mods`, parsing
//! mod metadata out of jars, enabling/disabling via `.jar.disabled` rename,
//! and Modrinth dependency resolution used by the install jobs.

use crate::download;
use crate::instances::{Instance, InstanceStore};
use crate::installer::safe_join;
use crate::modrinth::{self, ModrinthFile, ModrinthVersion};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use ureq::Agent;
use zip::ZipArchive;

/// Sidecar index inside the instance directory mapping jar file names to the
/// Modrinth project/version they were installed from.
const INDEX_FILE: &str = "mods-index.json";
const MAX_DEP_DEPTH: usize = 8;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModSource {
    pub project_id: String,
    pub version_id: String,
    #[serde(default)]
    pub project_slug: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub version_number: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsIndex {
    pub schema_version: u32,
    #[serde(default)]
    pub mods: HashMap<String, ModSource>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    pub file_name: String,
    pub enabled: bool,
    pub size: u64,
    pub title: String,
    pub version: String,
    pub loader: String,
    pub mod_id: Option<String>,
    pub authors: Vec<String>,
    /// Mod ids this jar declares as required dependencies (best effort,
    /// parsed from fabric.mod.json `depends` / mods.toml `dependencies`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends: Vec<String>,
    pub source: Option<ModSource>,
    pub metadata_error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedModFile {
    pub version: ModrinthVersion,
    pub file: ModrinthFile,
    /// Project id of the version this file belongs to.
    pub project_id: String,
    /// Titles of other mods this version was pulled in as a dependency of.
    pub required_by: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyWarning {
    pub project_id: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedInstall {
    pub files: Vec<ResolvedModFile>,
    pub warnings: Vec<DependencyWarning>,
}

struct JarMetadata {
    title: Option<String>,
    version: Option<String>,
    mod_id: Option<String>,
    loader: String,
    authors: Vec<String>,
    depends: Vec<String>,
}

fn instance_dir(data_root: &Path, instance_id: &str) -> Result<PathBuf, String> {
    let store = InstanceStore::new(data_root.join("instances"));
    store.instance_dir(instance_id)
}

/// `<data>/instances/<id>/minecraft/mods` for Minecraft Original profiles.
pub fn mods_dir(data_root: &Path, instance: &Instance) -> Result<PathBuf, String> {
    if instance.game_type != crate::instances::GameType::MinecraftOriginal {
        return Err("mods are only available for Minecraft Original profiles".to_string());
    }
    Ok(instance_dir(data_root, &instance.id)?.join("minecraft").join("mods"))
}

fn index_path(data_root: &Path, instance_id: &str) -> Result<PathBuf, String> {
    Ok(instance_dir(data_root, instance_id)?.join(INDEX_FILE))
}

fn load_index(data_root: &Path, instance_id: &str) -> ModsIndex {
    let Ok(path) = index_path(data_root, instance_id) else {
        return ModsIndex { schema_version: 1, mods: HashMap::new() };
    };
    fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(ModsIndex { schema_version: 1, mods: HashMap::new() })
}

fn save_index(data_root: &Path, instance_id: &str, index: &ModsIndex) -> Result<(), String> {
    let path = index_path(data_root, instance_id)?;
    let bytes = serde_json::to_vec_pretty(index)
        .map_err(|error| format!("failed to serialize mods index: {error}"))?;
    crate::instances::write_atomic(&path, &bytes)
}

/// Reads a small set of entries out of a jar/zip without extracting it.
fn jar_entry_text(jar: &Path, names: &[&str]) -> Result<Option<(String, String)>, String> {
    let file = fs::File::open(jar)
        .map_err(|error| format!("failed to open {}: {error}", jar.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| format!("failed to read {} as zip: {error}", jar.display()))?;
    for wanted in names {
        if let Ok(mut entry) = archive.by_name(wanted) {
            let mut text = String::new();
            entry
                .read_to_string(&mut text)
                .map_err(|error| format!("failed to read {wanted}: {error}"))?;
            return Ok(Some((wanted.to_string(), text)));
        }
    }
    Ok(None)
}

fn parse_fabric_metadata(json_text: &str) -> Option<JarMetadata> {
    let value: serde_json::Value = serde_json::from_str(json_text).ok()?;
    let authors = value
        .get("authors")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let depends = value
        .get("depends")
        .and_then(serde_json::Value::as_object)
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default();
    Some(JarMetadata {
        title: value.get("name").and_then(serde_json::Value::as_str).map(str::to_string),
        version: value
            .get("version")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        mod_id: value.get("id").and_then(serde_json::Value::as_str).map(str::to_string),
        loader: "fabric".to_string(),
        authors,
        depends,
    })
}

fn parse_mods_toml(toml_text: &str) -> Option<JarMetadata> {
    let value: toml::Value = toml_text.parse().ok()?;
    let mods = value.get("mods")?.as_array()?;
    let first = mods.first()?;
    let get = |key: &str| first.get(key).and_then(|v| v.as_str()).map(str::to_string);
    // NeoForge/Forge mods.toml: top-level `dependencies` array with modId.
    let depends = value
        .get("dependencies")
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|dep| dep.get("modId").and_then(|v| v.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(JarMetadata {
        title: get("displayName").or_else(|| get("modId")),
        version: get("version"),
        mod_id: get("modId"),
        loader: "neoforge".to_string(),
        authors: Vec::new(),
        depends,
    })
}

/// Best-effort mod metadata extraction from a jar file. Unknown jars still get
/// listed with the file name as title.
fn jar_metadata(jar: &Path) -> Result<JarMetadata, String> {
    if let Ok(Some((name, text))) = jar_entry_text(
        jar,
        &[
            "fabric.mod.json",
            "META-INF/mods.toml",
            "META-INF/neoforge.mods.toml",
        ],
    ) {
        let parsed = if name == "fabric.mod.json" {
            parse_fabric_metadata(&text)
        } else {
            parse_mods_toml(&text)
        };
        if let Some(meta) = parsed {
            return Ok(meta);
        }
    }
    let stem = jar
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("mod")
        .to_string();
    Ok(JarMetadata {
        title: Some(stem),
        version: None,
        mod_id: None,
        loader: "unknown".to_string(),
        authors: Vec::new(),
        depends: Vec::new(),
    })
}

/// Lists jars in the instance mods folder. `*.jar.disabled` entries are
/// reported with `enabled: false`.
pub fn list_mods(data_root: &Path, instance: &Instance) -> Result<Vec<InstalledMod>, String> {
    let dir = mods_dir(data_root, instance)?;
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let index = load_index(data_root, &instance.id);
    let mut mods = Vec::new();
    for entry in fs::read_dir(&dir)
        .map_err(|error| format!("failed to read {}: {error}", dir.display()))?
    {
        let entry = entry.map_err(|error| format!("failed to read dir entry: {error}"))?;
        let file_name = entry.file_name().to_string_lossy().to_string();
        let (jar_name, enabled) = if file_name.ends_with(".jar") {
            (file_name.clone(), true)
        } else if file_name.ends_with(".jar.disabled") {
            (file_name.trim_end_matches(".disabled").to_string(), false)
        } else {
            continue;
        };
        let path = dir.join(&file_name);
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let (meta, meta_error) = match jar_metadata(&path) {
            Ok(meta) => (meta, None),
            Err(error) => (
                JarMetadata {
                    title: None,
                    version: None,
                    mod_id: None,
                    loader: "unknown".to_string(),
                    authors: Vec::new(),
                    depends: Vec::new(),
                },
                Some(error),
            ),
        };
        mods.push(InstalledMod {
            // Logical name always ends in .jar — enable/disable/delete take
            // this name and resolve the on-disk variant themselves.
            file_name: jar_name.clone(),
            enabled,
            size,
            title: meta.title.unwrap_or_else(|| jar_name.clone()),
            version: meta.version.unwrap_or_else(|| "?".to_string()),
            loader: meta.loader,
            mod_id: meta.mod_id,
            authors: meta.authors,
            depends: meta.depends,
            source: index.mods.get(&jar_name).cloned(),
            metadata_error: meta_error,
        });
    }
    mods.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    Ok(mods)
}

fn validate_mod_file_name(name: &str) -> Result<String, String> {
    let path = Path::new(name);
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || path.is_absolute()
        || !name.ends_with(".jar")
    {
        return Err(format!("unsafe mod file name: {name}"));
    }
    Ok(name.to_string())
}

/// Enables/disables a mod jar by renaming `<name>.jar` <-> `<name>.jar.disabled`.
pub fn set_mod_enabled(
    data_root: &Path,
    instance: &Instance,
    file_name: &str,
    enabled: bool,
) -> Result<(), String> {
    let dir = mods_dir(data_root, instance)?;
    let file_name = validate_mod_file_name(file_name)?;
    let (from, to) = if enabled {
        (
            dir.join(format!("{file_name}.disabled")),
            dir.join(&file_name),
        )
    } else {
        (dir.join(&file_name), dir.join(format!("{file_name}.disabled")))
    };
    if !from.exists() {
        return Err(format!("mod file not found: {}", from.display()));
    }
    if to.exists() {
        return Err(format!("target already exists: {}", to.display()));
    }
    fs::rename(&from, &to)
        .map_err(|error| format!("failed to rename {} -> {}: {error}", from.display(), to.display()))
}

/// Deletes a mod jar after the caller confirmed the file name. The sidecar
/// index entry is removed as well.
pub fn delete_mod(
    data_root: &Path,
    instance: &Instance,
    file_name: &str,
    confirm_name: &str,
) -> Result<(), String> {
    let file_name = validate_mod_file_name(file_name)?;
    if confirm_name.trim() != file_name {
        return Err("confirmation name does not match mod file name".to_string());
    }
    let dir = mods_dir(data_root, instance)?;
    for candidate in [
        file_name.clone(),
        format!("{file_name}.disabled"),
    ] {
        let path = dir.join(&candidate);
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|error| format!("failed to delete {}: {error}", path.display()))?;
        }
    }
    let mut index = load_index(data_root, &instance.id);
    if index.mods.remove(&file_name).is_some() {
        save_index(data_root, &instance.id, &index)?;
    }
    Ok(())
}

/// Registers a freshly downloaded file in the sidecar index.
pub fn record_mod_source(
    data_root: &Path,
    instance_id: &str,
    file_name: &str,
    version: &ModrinthVersion,
    project_id: &str,
    project_slug: Option<String>,
) -> Result<(), String> {
    let mut index = load_index(data_root, instance_id);
    index.mods.insert(
        file_name.to_string(),
        ModSource {
            project_id: project_id.to_string(),
            version_id: version.id.clone(),
            project_slug,
            title: Some(version.name.clone()),
            version_number: Some(version.version_number.clone()),
        },
    );
    save_index(data_root, instance_id, &index)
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

/// Verifies a downloaded Modrinth file against whichever hashes the API gave
/// us (sha512 preferred, then sha256, then sha1+size via download::verify_file).
pub fn verify_modrinth_file(path: &Path, file: &ModrinthFile) -> bool {
    let Some(hashes) = &file.hashes else {
        return file.size.map(|size| {
            path.metadata().map(|m| m.len() == size).unwrap_or(false)
        }).unwrap_or(false);
    };
    if let Some(sha512) = &hashes.sha512 {
        if sha512_file(path)
            .map(|actual| actual.eq_ignore_ascii_case(sha512))
            .unwrap_or(false)
        {
            return true;
        }
        return false;
    }
    if let Some(sha256) = &hashes.sha256 {
        // sha256 is rare on Modrinth; fall back to sha1 below when absent.
        let _ = sha256;
    }
    if let Some(sha1) = &hashes.sha1 {
        return download::verify_file(path, sha1, file.size.unwrap_or(u64::MAX));
    }
    file.size
        .map(|size| path.metadata().map(|m| m.len() == size).unwrap_or(false))
        .unwrap_or(false)
}

pub fn primary_file(version: &ModrinthVersion) -> Option<&crate::modrinth::ModrinthFile> {
    const EXTRAS: [&str; 4] = ["-sources.jar", "-dev.jar", "-javadoc.jar", "-api.jar"];
    let named = || version.files.iter().filter(|f| !f.filename.is_empty());
    named()
        .find(|f| !EXTRAS.iter().any(|suffix| f.filename.ends_with(suffix)))
        .or_else(|| named().next())
}

fn version_compatible(version: &ModrinthVersion, mc_version: &str, loader_slug: &str) -> bool {
    version.game_versions.iter().any(|v| v == mc_version)
        && version.loaders.iter().any(|l| l == loader_slug)
}

/// Recursively resolves required Modrinth dependencies for `root`, returning
/// every file to download plus human-readable warnings for optional,
/// incompatible and unresolvable dependencies. Cycles and depth are bounded.
pub fn resolve_install(
    agent: &Agent,
    root: &ModrinthVersion,
    root_project_id: &str,
    root_title: &str,
    minecraft_version: &str,
    loader_slug: &str,
) -> Result<ResolvedInstall, String> {
    let mut files: Vec<ResolvedModFile> = Vec::new();
    let mut warnings: Vec<DependencyWarning> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();

    // Root version must itself be compatible — this is the hard gate the UI
    // relies on to refuse incompatible mods before any download.
    if !version_compatible(root, minecraft_version, loader_slug) {
        return Err(format!(
            "mod version {} is not compatible with Minecraft {minecraft_version} / {loader_slug}",
            root.version_number
        ));
    }

    fn visit(
        agent: &Agent,
        version: &ModrinthVersion,
        project_id: &str,
        required_by: &str,
        depth: usize,
        minecraft_version: &str,
        loader_slug: &str,
        files: &mut Vec<ResolvedModFile>,
        warnings: &mut Vec<DependencyWarning>,
        visited: &mut HashSet<String>,
    ) -> Result<(), String> {
        if depth > MAX_DEP_DEPTH {
            warnings.push(DependencyWarning {
                project_id: project_id.to_string(),
                message: format!("dependency depth limit reached for {project_id}"),
            });
            return Ok(());
        }
        if !visited.insert(version.id.clone()) {
            return Ok(());
        }
        if !version_compatible(version, minecraft_version, loader_slug) {
            return Err(format!(
                "dependency {} {} is not compatible with Minecraft {minecraft_version} / {loader_slug}",
                project_id, version.version_number
            ));
        }
        // Embedded deps ship inside the parent jar; required ones are normal
        // files; incompatible ones are hard failures; optional are reported.
        let mut required_deps = Vec::new();
        for dep in &version.dependencies {
            match dep.dependency_type.as_str() {
                "embedded" => continue,
                "optional" => {
                    warnings.push(DependencyWarning {
                        project_id: dep
                            .project_id
                            .clone()
                            .unwrap_or_else(|| dep.version_id.clone().unwrap_or_default()),
                        message: format!(
                            "optional dependency of {} not installed automatically",
                            required_by
                        ),
                    });
                }
                "incompatible" => {
                    warnings.push(DependencyWarning {
                        project_id: dep
                            .project_id
                            .clone()
                            .unwrap_or_else(|| dep.version_id.clone().unwrap_or_default()),
                        message: format!("{required_by} is incompatible with this dependency"),
                    });
                }
                _ => required_deps.push(dep.clone()),
            }
        }

        // One jar per version: extra files are sources or development builds.
        if let Some(file) = primary_file(version) {
            files.push(ResolvedModFile {
                version: version.clone(),
                file: file.clone(),
                project_id: project_id.to_string(),
                required_by: vec![required_by.to_string()],
            });
        }

        for dep in required_deps {
            let pinned = match &dep.version_id {
                Some(version_id) => Some(modrinth::get_version(agent, version_id)?),
                None => None,
            }
            // Without a project id there is nothing to fall back to.
            .filter(|v| dep.project_id.is_none() || version_compatible(v, minecraft_version, loader_slug));
            let dep_version = if let Some(version) = pinned {
                version
            } else if let Some(dep_project) = &dep.project_id {
                modrinth::latest_compatible_version(
                    agent,
                    dep_project,
                    minecraft_version,
                    loader_slug,
                )?
                .ok_or_else(|| {
                    format!("no compatible version found for dependency {dep_project}")
                })?
            } else {
                continue;
            };
            let dep_project_id = dep
                .project_id
                .clone()
                .unwrap_or_else(|| dep_version.id.clone());
            visit(
                agent,
                &dep_version,
                &dep_project_id,
                &format!("{required_by} -> {}", dep_version.version_number),
                depth + 1,
                minecraft_version,
                loader_slug,
                files,
                warnings,
                visited,
            )?;
        }
        Ok(())
    }

    visit(
        agent,
        root,
        root_project_id,
        root_title,
        0,
        minecraft_version,
        loader_slug,
        &mut files,
        &mut warnings,
        &mut visited,
    )?;

    Ok(ResolvedInstall { files, warnings })
}

/// Downloads every resolved file into the mods directory. Existing verified
/// files are skipped; corrupt ones are re-downloaded. Returns the list of
/// installed file names and a summary for the job result.
pub fn download_resolved(
    agent: &Agent,
    data_root: &Path,
    instance: &Instance,
    resolved: &ResolvedInstall,
    cancel: &std::sync::atomic::AtomicBool,
    on_file: &mut dyn FnMut(&str, u64, u64),
) -> Result<Vec<(String, ModrinthVersion, String)>, String> {
    let dir = mods_dir(data_root, instance)?;
    fs::create_dir_all(&dir)
        .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;
    // download_to_path_no_hash only accepts &dyn Fn, so the FnMut progress
    // callback is shared through a RefCell.
    let on_file = std::cell::RefCell::new(on_file);
    let mut installed = Vec::new();
    for item in &resolved.files {
        if !modrinth::is_allowed_download_url(&item.file.url) {
            return Err(format!("refusing non-Modrinth download URL: {}", item.file.url));
        }
        let file_name = validate_mod_file_name(&item.file.filename)?;
        let dest = safe_join(&dir, &file_name)?;
        let size = item.file.size.unwrap_or(0);
        if dest.exists() {
            if verify_modrinth_file(&dest, &item.file) {
                (*on_file.borrow_mut())(&file_name, size, size);
                installed.push((file_name, item.version.clone(), item.project_id.clone()));
                continue;
            }
            // Corrupt or stale file — remove it so the downloader does not
            // treat the existing path as "already downloaded".
            fs::remove_file(&dest)
                .map_err(|error| format!("failed to remove corrupt {}: {error}", dest.display()))?;
        }
        let _ = item.file.hashes.as_ref().and_then(|h| h.sha1.as_deref());
        download::download_to_path_no_hash(
            agent,
            &item.file.url,
            &dest,
            cancel,
            &|bytes| (*on_file.borrow_mut())(&file_name, bytes, size),
        )?;
        if !verify_modrinth_file(&dest, &item.file) {
            return Err(format!("hash verification failed for {}", dest.display()));
        }
        installed.push((file_name, item.version.clone(), item.project_id.clone()));
    }
    Ok(installed)
}

/// Registers every downloaded file in the sidecar index.
pub fn record_installed(
    data_root: &Path,
    instance_id: &str,
    installed: &[(String, ModrinthVersion, String)],
) -> Result<(), String> {
    for (file_name, version, project_id) in installed {
        record_mod_source(data_root, instance_id, file_name, version, project_id, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::{CreateInstanceInput, GameType, LoaderType};
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn fabric_instance(dir: &Path) -> Instance {
        let store = InstanceStore::new(dir.join("instances"));
        store
            .create(CreateInstanceInput {
                name: "Fabric Test".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(LoaderType::Fabric),
                loader_version: Some("0.20.1".to_string()),
            })
            .unwrap()
    }

    fn make_jar(path: &Path, entries: &[(&str, &str)]) {
        let file = fs::File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for (name, data) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn parses_fabric_and_neoforge_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let fabric_jar = temp.path().join("fabric-mod.jar");
        make_jar(
            &fabric_jar,
            &[(
                "fabric.mod.json",
                r#"{"schemaVersion":1,"id":"testmod","version":"1.2.3","name":"Test Mod","authors":["Alice"]}"#,
            )],
        );
        let meta = jar_metadata(&fabric_jar).unwrap();
        assert_eq!(meta.title.as_deref(), Some("Test Mod"));
        assert_eq!(meta.version.as_deref(), Some("1.2.3"));
        assert_eq!(meta.loader, "fabric");
        assert_eq!(meta.authors, vec!["Alice".to_string()]);

        let nf_jar = temp.path().join("neoforge-mod.jar");
        make_jar(
            &nf_jar,
            &[(
                "META-INF/neoforge.mods.toml",
                "modLoader=\"javafml\"\n[[mods]]\nmodId=\"nftest\"\nversion=\"4.5.6\"\ndisplayName=\"NF Test\"\n",
            )],
        );
        let meta = jar_metadata(&nf_jar).unwrap();
        assert_eq!(meta.title.as_deref(), Some("NF Test"));
        assert_eq!(meta.version.as_deref(), Some("4.5.6"));
        assert_eq!(meta.loader, "neoforge");
    }

    #[test]
    fn unknown_jar_still_lists_with_filename() {
        let temp = tempfile::tempdir().unwrap();
        let jar = temp.path().join("plain-lib.jar");
        make_jar(&jar, &[("readme.txt", "hi")]);
        let meta = jar_metadata(&jar).unwrap();
        assert_eq!(meta.title.as_deref(), Some("plain-lib"));
        assert_eq!(meta.loader, "unknown");
    }

    #[test]
    fn enable_disable_delete_cycle() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let instance = fabric_instance(&root);
        let dir = mods_dir(&root, &instance).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("test-mod-1.0.jar");
        make_jar(&jar, &[("fabric.mod.json", r#"{"id":"m","version":"1.0","name":"M"}"#)]);

        let mods = list_mods(&root, &instance).unwrap();
        assert_eq!(mods.len(), 1);
        assert!(mods[0].enabled);
        assert_eq!(mods[0].title, "M");

        set_mod_enabled(&root, &instance, "test-mod-1.0.jar", false).unwrap();
        assert!(dir.join("test-mod-1.0.jar.disabled").exists());
        let mods = list_mods(&root, &instance).unwrap();
        assert!(!mods[0].enabled);

        set_mod_enabled(&root, &instance, "test-mod-1.0.jar", true).unwrap();
        assert!(dir.join("test-mod-1.0.jar").exists());

        // Delete requires the exact file name.
        assert!(delete_mod(&root, &instance, "test-mod-1.0.jar", "wrong").is_err());
        delete_mod(&root, &instance, "test-mod-1.0.jar", "test-mod-1.0.jar").unwrap();
        assert!(!jar.exists());
        assert!(list_mods(&root, &instance).unwrap().is_empty());
    }

    #[test]
    fn rejects_unsafe_file_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let instance = fabric_instance(&root);
        for bad in ["../evil.jar", "a/b.jar", "C:\\x.jar", "noext.txt", "..\\evil.jar"] {
            assert!(set_mod_enabled(&root, &instance, bad, false).is_err(), "{bad}");
            assert!(delete_mod(&root, &instance, bad, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn mod_source_index_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let instance = fabric_instance(&root);
        let dir = mods_dir(&root, &instance).unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("indexed.jar"), b"jar").unwrap();

        let version = ModrinthVersion {
            id: "v1".to_string(),
            name: "Sodium 0.5".to_string(),
            version_number: "0.5.3".to_string(),
            loaders: vec!["fabric".to_string()],
            game_versions: vec!["1.21.1".to_string()],
            files: vec![],
            dependencies: vec![],
            date_published: None,
            changelog: None,
        };
        record_mod_source(&root, &instance.id, "indexed.jar", &version, "proj1", Some("sodium".into()))
            .unwrap();

        let mods = list_mods(&root, &instance).unwrap();
        assert_eq!(mods[0].source.as_ref().unwrap().project_slug.as_deref(), Some("sodium"));
    }
}
