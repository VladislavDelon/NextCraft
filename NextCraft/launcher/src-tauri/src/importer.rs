//! Import of worlds and modpack folders (or their zip archives) into a
//! configuration. Archives are unpacked into a temporary folder first, so
//! folders and archives go through the same checks.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

use crate::instances::{GameType, InstanceStore};

/// Top-level entries copied from a modpack; everything else (launcher files,
/// logs, caches, the game itself) is ignored.
const PACK_ENTRIES: [&str; 11] = [
    "mods", "config", "defaultconfigs", "kubejs", "scripts", "resourcepacks", "shaderpacks", "saves",
    "datapacks", "options.txt", "servers.dat",
];
const SKIPPED_JARS: [&str; 3] = ["-sources.jar", "-dev.jar", "-javadoc.jar"];

#[derive(Debug, Serialize)]
pub struct ImportReport {
    /// Name of the world, or of the configuration for a modpack.
    pub name: String,
    pub files: u64,
}

fn game_dir(data_root: &Path, instance_id: &str) -> Result<PathBuf, String> {
    let instance = InstanceStore::new(data_root.join("instances")).get(instance_id)?;
    if instance.game_type != GameType::MinecraftOriginal {
        return Err("импорт доступен только для конфигураций Minecraft".to_string());
    }
    Ok(data_root.join("instances").join(&instance.id).join(&instance.game_directory))
}

fn is_zip(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(archive).map_err(|e| format!("не удалось открыть {}: {e}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("это не zip-архив: {e}"))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("повреждённый архив: {e}"))?;
        // Entries that would leave the folder (`../`, absolute paths) are skipped.
        let Some(relative) = entry.enclosed_name() else { continue };
        let target = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = fs::File::create(&target).map_err(|e| format!("{}: {e}", target.display()))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("{}: {e}", target.display()))?;
        }
    }
    Ok(())
}

/// The folder itself or a folder up to two levels below it that matches.
fn find_root(dir: &Path, depth: u32, matches: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    if matches(dir) {
        return Some(dir.to_path_buf());
    }
    if depth == 0 {
        return None;
    }
    let mut subdirs: Vec<PathBuf> = fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subdirs.sort();
    subdirs.iter().find_map(|sub| find_root(sub, depth - 1, matches))
}

fn clean_name(raw: &str) -> String {
    let name: String = raw
        .trim()
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c })
        .collect();
    let name = name.trim_matches(|c| c == '.' || c == ' ');
    if name.is_empty() { "Imported" } else { name }.to_string()
}

fn unique_dir(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| parent.join(format!("{name} ({n})")))
        .find(|p| !p.exists())
        .expect("endless range")
}

fn copy_tree(src: &Path, dst: &Path) -> Result<u64, String> {
    fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    let mut files = 0;
    for entry in fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))?.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let target = dst.join(&name);
        if path.is_dir() {
            files += copy_tree(&path, &target)?;
        } else if name != "session.lock" && !SKIPPED_JARS.iter().any(|s| name.ends_with(s)) {
            fs::copy(&path, &target).map_err(|e| format!("{}: {e}", path.display()))?;
            files += 1;
        }
    }
    Ok(files)
}

/// Folder to read from: the source itself, or an unpacked copy of the archive.
struct Staged {
    dir: PathBuf,
    temp: Option<PathBuf>,
}

impl Staged {
    fn new(data_root: &Path, source: &Path) -> Result<Self, String> {
        if source.is_dir() {
            return Ok(Self { dir: source.to_path_buf(), temp: None });
        }
        if !source.is_file() || !is_zip(source) {
            return Err("выберите папку или zip-архив".to_string());
        }
        let temp = data_root.join("tmp").join(format!("import-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
        let staged = Self { dir: temp.clone(), temp: Some(temp) };
        extract_zip(source, &staged.dir)?;
        Ok(staged)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(temp) = &self.temp {
            let _ = fs::remove_dir_all(temp);
        }
    }
}

fn source_name(source: &Path) -> String {
    source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Copies a Minecraft world (a folder with `level.dat`) into `saves/`.
pub fn import_world(data_root: &Path, instance_id: &str, source: &Path) -> Result<ImportReport, String> {
    let saves = game_dir(data_root, instance_id)?.join("saves");
    let staged = Staged::new(data_root, source)?;
    let root = find_root(&staged.dir, 2, &|d| d.join("level.dat").is_file())
        .ok_or("в выбранном месте нет мира: не найден файл level.dat")?;
    let name = if root == staged.dir { source_name(source) } else { root.file_name().unwrap().to_string_lossy().into_owned() };
    let name = clean_name(&name);
    let dest = unique_dir(&saves, &name);
    let files = copy_tree(&root, &dest)?;
    Ok(ImportReport { name: dest.file_name().unwrap().to_string_lossy().into_owned(), files })
}

/// Merges the contents of a modpack (`mods`, `config`, `saves`, ...) into the
/// configuration. Existing files with the same name are replaced.
pub fn import_pack(data_root: &Path, instance_id: &str, source: &Path) -> Result<ImportReport, String> {
    let game = game_dir(data_root, instance_id)?;
    let staged = Staged::new(data_root, source)?;
    let root = find_root(&staged.dir, 2, &|d| ["mods", "config", "saves"].iter().any(|e| d.join(e).is_dir()))
        .ok_or("в выбранном месте нет сборки: не найдены папки mods или config")?;
    let mut files = 0;
    for entry in PACK_ENTRIES {
        let from = root.join(entry);
        if from.is_dir() {
            files += copy_tree(&from, &game.join(entry))?;
        } else if from.is_file() {
            fs::create_dir_all(&game).map_err(|e| e.to_string())?;
            fs::copy(&from, game.join(entry)).map_err(|e| e.to_string())?;
            files += 1;
        }
    }
    Ok(ImportReport { name: source_name(source), files })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::{CreateInstanceInput, LoaderType};
    use std::io::Write;

    fn fixture() -> (PathBuf, String, PathBuf) {
        let root = std::env::temp_dir().join(format!("nc-import-{}", uuid::Uuid::new_v4()));
        let instance = InstanceStore::new(root.join("instances"))
            .create(CreateInstanceInput {
                name: "Test".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(LoaderType::Vanilla),
                loader_version: None,
            })
            .unwrap();
        let game = root.join("instances").join(&instance.id).join(&instance.game_directory);
        (root, instance.id, game)
    }

    fn write(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn zip_of(path: &Path, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, body) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn world_folder_is_copied_without_session_lock() {
        let (root, id, game) = fixture();
        let src = root.join("src").join("My World");
        write(&src.join("level.dat"), "x");
        write(&src.join("session.lock"), "x");
        write(&src.join("region").join("r.0.0.mca"), "x");
        let report = import_world(&root, &id, &src).unwrap();
        assert_eq!(report.name, "My World");
        assert!(game.join("saves/My World/region/r.0.0.mca").is_file());
        assert!(!game.join("saves/My World/session.lock").exists());
        // A second import does not overwrite the first.
        assert_eq!(import_world(&root, &id, &src).unwrap().name, "My World (2)");
    }

    #[test]
    fn world_zip_with_nested_folder_and_unsafe_entry() {
        let (root, id, game) = fixture();
        let archive = root.join("w.zip");
        zip_of(&archive, &[("Cool/level.dat", "x"), ("Cool/data/a.dat", "x"), ("../evil.txt", "x")]);
        assert_eq!(import_world(&root, &id, &archive).unwrap().name, "Cool");
        assert!(game.join("saves/Cool/data/a.dat").is_file());
        assert!(!root.join("evil.txt").exists() && !root.parent().unwrap().join("evil.txt").exists());
        assert!(!root.join("tmp").read_dir().unwrap().any(|_| true), "temporary folder is removed");
    }

    #[test]
    fn folder_without_level_dat_is_rejected() {
        let (root, id, _) = fixture();
        let src = root.join("src");
        write(&src.join("notes.txt"), "x");
        assert!(import_world(&root, &id, &src).unwrap_err().contains("level.dat"));
        assert!(import_pack(&root, &id, &src).is_err());
    }

    #[test]
    fn pack_in_dot_minecraft_keeps_only_game_folders() {
        let (root, id, game) = fixture();
        let src = root.join("Pack").join(".minecraft");
        write(&src.join("mods/a.jar"), "x");
        write(&src.join("mods/a-sources.jar"), "x");
        write(&src.join("config/a.toml"), "x");
        write(&src.join("options.txt"), "x");
        write(&src.join("logs/latest.log"), "x");
        let report = import_pack(&root, &id, &root.join("Pack")).unwrap();
        assert_eq!(report.files, 3);
        assert!(game.join("mods/a.jar").is_file() && game.join("config/a.toml").is_file() && game.join("options.txt").is_file());
        assert!(!game.join("mods/a-sources.jar").exists() && !game.join("logs/latest.log").exists());
    }
}
