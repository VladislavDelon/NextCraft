use std::path::{Path, PathBuf};

/// Subdirectories created under the portable data root. The data root
/// doubles as the Mojang-layout game directory (`versions/`, `libraries/`,
/// `assets/`, `natives/`) so official installers such as NeoForge/Fabric
/// can be pointed at it directly.
pub const SUBDIRS: &[&str] = &[
    "versions",
    "libraries",
    "assets",
    "natives",
    "java",
    "instances",
    "modpacks",
    "downloads",
    "backups",
    "logs",
    "config",
];

/// Root of all NextCraft data. Portable mode: `<dir of the launcher exe>/data`.
/// `NEXTCRAFT_DATA_DIR` overrides it (tests, custom portable setups).
/// Never falls back to %APPDATA% silently — game data must live inside the
/// launcher folder so the whole directory can be moved between machines.
pub fn data_root() -> Result<PathBuf, String> {
    if let Ok(dir) = std::env::var("NEXTCRAFT_DATA_DIR") {
        let dir = dir.trim();
        if !dir.is_empty() {
            return Ok(PathBuf::from(dir));
        }
    }
    let exe = std::env::current_exe()
        .map_err(|error| format!("failed to resolve current executable: {error}"))?;
    let exe_dir = exe
        .parent()
        .ok_or_else(|| "current executable has no parent directory".to_string())?;
    Ok(exe_dir.join("data"))
}

/// Legacy data root used before the portable layout: `%APPDATA%/NextCraft`.
/// Only consulted by the explicit migration flow; never used for new data.
pub fn legacy_data_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join("NextCraft"))
}

pub fn data_root_exists() -> Result<(PathBuf, bool), String> {
    let root = data_root()?;
    Ok((root.clone(), root.exists()))
}

/// Creates the portable data root and its subdirectories, then verifies the
/// location is actually writable. Returns a clear error instead of silently
/// falling back when the install folder is not writable (e.g. Program Files).
pub fn ensure_data_root() -> Result<(PathBuf, bool, Vec<String>), String> {
    let (root, existed) = data_root_exists()?;
    let mut created = Vec::new();
    for rel in SUBDIRS {
        let dir = root.join(rel);
        if !dir.exists() {
            std::fs::create_dir_all(&dir).map_err(|error| {
                format!(
                    "failed to create {}: {error}. Choose a launcher location \
                     writable by your user (not Program Files or a protected folder)",
                    dir.display()
                )
            })?;
            created.push((*rel).to_string());
        }
    }
    // Write probe: the directory tree may exist but still be read-only.
    let probe = root.join(".write-test");
    std::fs::write(&probe, b"ok").map_err(|error| {
        format!(
            "data directory {} is not writable: {error}. Move the NextCraft \
             Launcher folder to a location writable by your user",
            root.display()
        )
    })?;
    let _ = std::fs::remove_file(&probe);
    Ok((root, existed, created))
}

/// Instances live inside the active user's private root
/// (`data/users/<id>/instances`). Before any user is selected this falls
/// back to the shared root so pre-login code paths never panic.
pub fn instances_dir() -> Result<PathBuf, String> {
    match crate::users::active_user_root() {
        Ok(root) => Ok(root.join("instances")),
        Err(_) => Ok(data_root()?.join("instances")),
    }
}

pub fn java_dir() -> Result<PathBuf, String> {
    Ok(data_root()?.join("java"))
}

pub fn config_file() -> Result<PathBuf, String> {
    Ok(data_root()?.join("config.json"))
}

// ---------------------------------------------------------------------------
// Legacy %APPDATA%/NextCraft migration
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyDataInfo {
    pub path: String,
    pub exists: bool,
    /// True when a previous migration already ran (legacy dir was renamed
    /// aside as a backup).
    pub migrated: bool,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReport {
    pub migrated_files: u64,
    pub skipped_existing: u64,
    pub conflicts: u64,
    pub backup_path: String,
}

fn legacy_backup_dir(appdata_root: &Path) -> PathBuf {
    // Sibling of the legacy dir, e.g. %APPDATA%/NextCraft.migrated-<ts>.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    appdata_root
        .parent()
        .unwrap_or(appdata_root)
        .join(format!("NextCraft.migrated-{stamp}"))
}

fn dir_stats(root: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        files += 1;
        bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
    }
    (files, bytes)
}

/// Maps a legacy-relative path onto the new flat layout: the old
/// `shared/versions/...` tree becomes `versions/...` at the data root.
fn map_legacy_rel(rel: &Path) -> PathBuf {
    let mut components = rel.components();
    if let Some(std::path::Component::Normal(first)) = components.next() {
        if first == "shared" {
            return components.as_path().to_path_buf();
        }
    }
    rel.to_path_buf()
}

/// Reports whether legacy %APPDATA%/NextCraft data exists and how much.
pub fn legacy_data_info() -> Result<LegacyDataInfo, String> {
    let Some(legacy) = legacy_data_root() else {
        return Ok(LegacyDataInfo {
            path: String::new(),
            exists: false,
            migrated: false,
            files: 0,
            bytes: 0,
        });
    };
    let migrated = legacy_backup_dir(legacy.parent().unwrap_or(&legacy)).exists()
        || std::fs::read_dir(legacy.parent().unwrap_or(&legacy))
            .map(|entries| {
                entries.flatten().any(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("NextCraft.migrated-")
                })
            })
            .unwrap_or(false);
    if !legacy.exists() {
        return Ok(LegacyDataInfo {
            path: legacy.display().to_string(),
            exists: false,
            migrated,
            files: 0,
            bytes: 0,
        });
    }
    let (files, bytes) = dir_stats(&legacy);
    Ok(LegacyDataInfo {
        path: legacy.display().to_string(),
        exists: true,
        migrated,
        files,
        bytes,
    })
}

/// Migrates legacy `%APPDATA%/NextCraft` into the portable `data/` root.
///
/// Safety contract:
/// - files are COPIED (never moved/deleted up front);
/// - existing files in `data/` are never overwritten — mismatched sizes are
///   reported as conflicts and left untouched;
/// - every copied file is size-verified against the source;
/// - only after full verification the legacy directory is renamed aside to
///   `%APPDATA%/NextCraft.migrated-<ts>` as a recoverable backup.
pub fn migrate_legacy_data() -> Result<MigrationReport, String> {
    let legacy = legacy_data_root()
        .ok_or_else(|| "APPDATA is not set; nothing to migrate".to_string())?;
    if !legacy.exists() {
        return Err(format!("no legacy data found at {}", legacy.display()));
    }
    let (root, _, _) = ensure_data_root()?;
    migrate_legacy_data_from(&legacy, &root)
}

/// Core migration routine, split out so tests can run it against temp dirs.
fn migrate_legacy_data_from(legacy: &Path, root: &Path) -> Result<MigrationReport, String> {
    let mut migrated_files = 0u64;
    let mut skipped_existing = 0u64;
    let mut conflicts = 0u64;
    let mut copied: Vec<(PathBuf, u64)> = Vec::new();

    let entries: Vec<_> = walkdir::WalkDir::new(legacy)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .collect();

    for entry in &entries {
        let src = entry.path();
        let rel = src
            .strip_prefix(legacy)
            .map_err(|_| format!("failed to relativize {}", src.display()))?;
        let dst = root.join(map_legacy_rel(rel));
        if dst.exists() {
            let same = entry
                .metadata()
                .map(|m| dst.metadata().map(|d| d.len() == m.len()).unwrap_or(false))
                .unwrap_or(false);
            if same {
                skipped_existing += 1;
            } else {
                conflicts += 1;
            }
            continue;
        }
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
        }
        std::fs::copy(src, &dst).map_err(|error| {
            format!("failed to copy {} -> {}: {error}", src.display(), dst.display())
        })?;
        // Integrity check: size must match the source.
        let src_size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let dst_size = dst
            .metadata()
            .map(|m| m.len())
            .unwrap_or(0);
        if src_size != dst_size {
            return Err(format!(
                "integrity check failed for {} (size mismatch); migration aborted, \
                 existing data kept",
                dst.display()
            ));
        }
        copied.push((dst, src_size));
        migrated_files += 1;
    }

    // Post-copy verification: every file we actually copied must still
    // exist at its destination with the same size before we touch the
    // legacy directory. Pre-existing files (skipped or conflicts) are
    // intentionally left as they are.
    for (dst, expected_size) in &copied {
        let ok = dst
            .metadata()
            .map(|m| m.len() == *expected_size)
            .unwrap_or(false);
        if !ok {
            return Err(format!(
                "post-migration verification failed for {}; legacy data left in place",
                dst.display()
            ));
        }
    }

    // Verified — move the legacy directory aside as a backup instead of
    // deleting it, so the user can restore manually if needed.
    let backup = legacy_backup_dir(legacy);
    std::fs::rename(legacy, &backup).map_err(|error| {
        format!(
            "migration verified but failed to set legacy data aside: {error}. \
             Data was copied to {} successfully; you may rename {} manually.",
            root.display(),
            legacy.display()
        )
    })?;

    Ok(MigrationReport {
        migrated_files,
        skipped_existing,
        conflicts,
        backup_path: backup.display().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_legacy_rel_flattens_shared() {
        assert_eq!(
            map_legacy_rel(Path::new("shared/versions/1.21.1/1.21.1.json")),
            PathBuf::from("versions/1.21.1/1.21.1.json")
        );
        assert_eq!(
            map_legacy_rel(Path::new("instances/abc/instance.json")),
            PathBuf::from("instances/abc/instance.json")
        );
        assert_eq!(
            map_legacy_rel(Path::new("config.json")),
            PathBuf::from("config.json")
        );
    }

    #[test]
    fn migration_copies_flattens_and_preserves_legacy() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        // Legacy layout mimics %APPDATA%/NextCraft: a shared/ subtree plus
        // top-level files; the backup lands as a sibling directory.
        let legacy = base.join("NextCraft");
        let data = base.join("data");

        std::fs::create_dir_all(legacy.join("shared/versions/1.21.1")).unwrap();
        std::fs::write(legacy.join("shared/versions/1.21.1/1.21.1.json"), b"{}").unwrap();
        std::fs::create_dir_all(legacy.join("instances/inst1/minecraft/saves/world")).unwrap();
        std::fs::write(legacy.join("instances/inst1/instance.json"), b"{}").unwrap();
        std::fs::write(legacy.join("instances/inst1/minecraft/saves/world/level.dat"), b"world").unwrap();
        std::fs::write(legacy.join("config.json"), b"{\"old\":true}").unwrap();

        // Pre-existing data file that must NOT be overwritten (conflict).
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("config.json"), b"{\"brand_new_config\":true}").unwrap();

        let report = migrate_legacy_data_from(&legacy, &data).unwrap();
        assert_eq!(report.migrated_files, 3);
        assert_eq!(report.skipped_existing, 0);
        assert_eq!(report.conflicts, 1);

        // shared/ flattened into the new layout.
        assert!(data.join("versions/1.21.1/1.21.1.json").exists());
        assert!(data.join("instances/inst1/minecraft/saves/world/level.dat").exists());
        // Conflicting file kept the NEW data, not the legacy one.
        assert_eq!(
            std::fs::read(data.join("config.json")).unwrap(),
            b"{\"brand_new_config\":true}"
        );
        // Legacy directory was moved aside as a backup, not deleted.
        assert!(!legacy.exists());
        let backup = PathBuf::from(&report.backup_path);
        assert!(backup.exists());
        assert!(backup.join("config.json").exists());
    }

    #[test]
    fn migration_is_idempotent_and_never_duplicates() {
        let temp = tempfile::tempdir().unwrap();
        let legacy = temp.path().join("NextCraft");
        let data = temp.path().join("data");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("config.json"), b"{}").unwrap();

        let first = migrate_legacy_data_from(&legacy, &data).unwrap();
        assert_eq!(first.migrated_files, 1);
        // Second run: legacy dir no longer exists at that path.
        assert!(migrate_legacy_data_from(&legacy, &data).is_err());
    }
}
