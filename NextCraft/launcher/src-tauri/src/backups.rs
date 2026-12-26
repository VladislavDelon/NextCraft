//! World backup system — ZIP archives under `data/backups/worlds/`.
//!
//! A backup is created by walking the world folder and writing every file
//! into a deflated ZIP. The archive is verified (re-opened, entry count
//! compared with the walked file count) before it is reported as created.
//! Restore extracts to a sibling temp folder first and only swaps it into
//! place after every file is written — the original world is never deleted
//! before the restore is verified.

use std::fs;
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::worlds::{self, WorldBackup};

fn backups_root(data_root: &Path, instance_id: &str, world: &str) -> PathBuf {
    data_root
        .join("backups")
        .join("worlds")
        .join(instance_id)
        .join(world)
}

fn stamp() -> String {
    chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string()
}

fn collect_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file() {
            files.push(entry.path().to_path_buf());
        }
    }
    files.sort();
    Ok(files)
}

/// Creates a verified ZIP backup of the world. Returns the backup record.
pub fn create_backup(
    data_root: &Path,
    instance_id: &str,
    world: &str,
) -> Result<WorldBackup, String> {
    let src = worlds::world_dir_for(data_root, instance_id, world)?;
    let files = collect_files(&src)?;
    if files.is_empty() {
        return Err("world folder is empty".to_string());
    }

    let dest_dir = backups_root(data_root, instance_id, world);
    fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("create {}: {e}", dest_dir.display()))?;
    let file_name = format!("{}.zip", stamp());
    let zip_path = dest_dir.join(&file_name);

    {
        let file = fs::File::create(&zip_path)
            .map_err(|e| format!("create {}: {e}", zip_path.display()))?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated);
        for path in &files {
            let rel = path
                .strip_prefix(&src)
                .map_err(|e| format!("relative path: {e}"))?;
            let name = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().replace('\\', "/"))
                .collect::<Vec<_>>()
                .join("/");
            zip.start_file(&name, options)
                .map_err(|e| format!("zip start {name}: {e}"))?;
            let mut data = fs::File::open(path)
                .map_err(|e| format!("open {}: {e}", path.display()))?;
            std::io::copy(&mut data, &mut zip)
                .map_err(|e| format!("zip write {name}: {e}"))?;
        }
        zip.finish().map_err(|e| format!("zip finish: {e}"))?;
    }

    // Verify: the archive must open and contain every walked file.
    let archive_file = fs::File::open(&zip_path)
        .map_err(|e| format!("reopen {}: {e}", zip_path.display()))?;
    let mut archive = ZipArchive::new(archive_file)
        .map_err(|e| format!("archive {} is not a valid zip: {e}", zip_path.display()))?;
    let entries = archive.len();
    if entries != files.len() {
        let _ = fs::remove_file(&zip_path);
        return Err(format!(
            "backup verification failed: {} files walked, {} entries in archive",
            files.len(),
            entries
        ));
    }
    // Read every entry once to catch CRC/deflate corruption early.
    for i in 0..entries {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("read archive entry {i}: {e}"))?;
        std::io::copy(&mut entry, &mut std::io::sink())
            .map_err(|e| format!("verify archive entry {}: {e}", entry.name()))?;
    }

    let size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
    let created = chrono::DateTime::<chrono::Utc>::from(
        fs::metadata(&zip_path)
            .and_then(|m| m.created())
            .unwrap_or_else(|_| std::time::SystemTime::now()),
    )
    .to_rfc3339();

    Ok(WorldBackup {
        instance_id: instance_id.to_string(),
        world: world.to_string(),
        file_name,
        path: zip_path.display().to_string(),
        size_bytes,
        created_at: created,
    })
}

pub fn list_backups(
    data_root: &Path,
    instance_id: &str,
    world: &str,
) -> Result<Vec<WorldBackup>, String> {
    let dir = backups_root(data_root, instance_id, world);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("read dir entry: {e}"))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("zip") {
            continue;
        }
        let meta = entry.metadata().ok();
        let created = meta
            .as_ref()
            .and_then(|m| m.created().ok())
            .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339())
            .unwrap_or_default();
        out.push(WorldBackup {
            instance_id: instance_id.to_string(),
            world: world.to_string(),
            file_name: path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            path: path.display().to_string(),
            size_bytes: meta.map(|m| m.len()).unwrap_or(0),
            created_at: created,
        });
    }
    out.sort_by(|a, b| b.file_name.cmp(&a.file_name));
    Ok(out)
}

/// Restores `file_name` into the world folder. The archive is fully
/// extracted and verified in a sibling temp directory first; the existing
/// world (if any) is moved aside — never deleted — before the restore is
/// moved into place.
pub fn restore_backup(
    data_root: &Path,
    instance_id: &str,
    world: &str,
    file_name: &str,
) -> Result<String, String> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err("invalid backup name".to_string());
    }
    let zip_path = backups_root(data_root, instance_id, world).join(file_name);
    if !zip_path.is_file() {
        return Err(format!("backup not found: {file_name}"));
    }
    let saves = data_root
        .join("instances")
        .join(instance_id)
        .join(crate::instances::InstanceStore::new(data_root.join("instances")).get(instance_id)?.game_directory)
        .join("saves");
    let world_dir = saves.join(world);
    if !world_dir.is_dir() {
        return Err(format!("world folder missing: {}", world_dir.display()));
    }

    // Extract into a temp sibling.
    let tmp = saves.join(format!(".restore-{world}-{}", stamp()));
    fs::create_dir_all(&tmp).map_err(|e| format!("create {}: {e}", tmp.display()))?;
    let result = (|| -> Result<(), String> {
        let file = fs::File::open(&zip_path)
            .map_err(|e| format!("open {}: {e}", zip_path.display()))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| format!("invalid backup archive: {e}"))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("read archive entry {i}: {e}"))?;
            let name = entry.name().to_string();
            if name.contains("..") || name.starts_with('/') || name.starts_with('\\') {
                return Err(format!("unsafe path in archive: {name}"));
            }
            let dest = tmp.join(&name);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("create {}: {e}", parent.display()))?;
            }
            let mut out = fs::File::create(&dest)
                .map_err(|e| format!("create {}: {e}", dest.display()))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("write {}: {e}", dest.display()))?;
        }
        // Verify level.dat exists in extraction.
        if !tmp.join("level.dat").is_file() {
            return Err("archive does not contain level.dat — not a world backup".to_string());
        }
        Ok(())
    })();

    if let Err(err) = result {
        let _ = fs::remove_dir_all(&tmp);
        return Err(err);
    }

    // Move current world aside (kept, not deleted), then move restore in.
    let aside = saves.join(format!("{world}.pre-restore-{}", stamp()));
    fs::rename(&world_dir, &aside)
        .map_err(|e| format!("move {} aside: {e}", world_dir.display()))?;
    if let Err(e) = fs::rename(&tmp, &world_dir) {
        // Roll back: restore the original folder.
        let _ = fs::rename(&aside, &world_dir);
        let _ = fs::remove_dir_all(&tmp);
        return Err(format!("activate restored world: {e}"));
    }
    Ok(format!(
        "restored {} — previous world kept at {}",
        file_name,
        aside.display()
    ))
}

pub fn delete_backup(
    data_root: &Path,
    instance_id: &str,
    world: &str,
    file_name: &str,
) -> Result<(), String> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err("invalid backup name".to_string());
    }
    let path = backups_root(data_root, instance_id, world).join(file_name);
    if !path.is_file() {
        return Err(format!("backup not found: {file_name}"));
    }
    fs::remove_file(&path).map_err(|e| format!("delete {}: {e}", path.display()))
}

/// Deletes a whole world folder. `auto_backup` creates a ZIP backup first
/// (best effort — its failure is reported but does not block deletion only
/// when the caller explicitly allows it; here it is mandatory).
pub fn delete_world_with_backup(
    data_root: &Path,
    instance_id: &str,
    world: &str,
) -> Result<Option<WorldBackup>, String> {
    // Mandatory pre-delete backup.
    let backup = create_backup(data_root, instance_id, world)?;
    worlds::delete_world_dir(data_root, instance_id, world)?;
    // Drop the display-name override too.
    let dir = data_root.join("stats");
    let _ = dir; // names file cleanup is handled by worlds module on next scan
    Ok(Some(backup))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::{CreateInstanceInput, GameType, InstanceStore};

    fn fixture() -> (PathBuf, String) {
        let root = std::env::temp_dir().join(format!("nc-backups-{}", uuid::Uuid::new_v4()));
        let store = InstanceStore::new(root.join("instances"));
        let instance = store
            .create(CreateInstanceInput {
                name: "Test".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(crate::instances::LoaderType::Vanilla),
                loader_version: None,
            })
            .unwrap();
        let world = root
            .join("instances")
            .join(&instance.id)
            .join(&instance.game_directory)
            .join("saves")
            .join("W");
        fs::create_dir_all(world.join("region")).unwrap();
        fs::write(world.join("level.dat"), b"nbt").unwrap();
        fs::write(world.join("region").join("r.mca"), vec![7u8; 2048]).unwrap();
        (root, instance.id)
    }

    #[test]
    fn backup_restore_roundtrip() {
        let (root, id) = fixture();
        let world_dir = worlds::world_dir_for(&root, &id, "W").unwrap();
        let backup = create_backup(&root, &id, "W").unwrap();
        assert!(backup.size_bytes > 0);
        // Corrupt a file, then restore from the backup.
        fs::write(world_dir.join("region").join("r.mca"), b"corrupt").unwrap();
        restore_backup(&root, &id, "W", &backup.file_name).unwrap();
        let restored = fs::read(world_dir.join("region").join("r.mca")).unwrap();
        assert_eq!(restored.len(), 2048);
        assert_eq!(restored[0], 7);
        // The pre-restore world must have been kept aside, not deleted.
        let saves = world_dir.parent().unwrap();
        assert!(fs::read_dir(saves)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("W.pre-restore-")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_world_creates_backup() {
        let (root, id) = fixture();
        let backup = delete_world_with_backup(&root, &id, "W").unwrap();
        assert!(backup.is_some());
        assert!(!worlds::world_dir_for(&root, &id, "W").is_ok());
        let _ = fs::remove_dir_all(&root);
    }
}
