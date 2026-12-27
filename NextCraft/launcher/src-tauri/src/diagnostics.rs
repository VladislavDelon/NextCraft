//! Read-only diagnostics checks (Stage L16).
//!
//! Every check is safe: nothing here modifies game or user files. Results
//! are reported honestly — a check that cannot verify something says so
//! instead of claiming success.

use std::fs;
use std::path::Path;

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckItem {
    pub name: String,
    /// "ok" | "warn" | "error" | "info" | "skip"
    pub status: String,
    pub detail: String,
    /// Health-center grouping ("launcher", "storage", "java", ...).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub component: String,
    /// Stable machine-readable error code, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Suggested remediation shown to the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsReport {
    pub checked_at: String,
    pub ok: u32,
    pub warnings: u32,
    pub errors: u32,
    pub items: Vec<CheckItem>,
}

impl DiagnosticsReport {
    fn new() -> Self {
        Self {
            checked_at: chrono::Utc::now().to_rfc3339(),
            ok: 0,
            warnings: 0,
            errors: 0,
            items: Vec::new(),
        }
    }

    fn push(&mut self, name: &str, status: &str, detail: impl Into<String>) {
        self.push_ex(name, status, detail, "", None, None);
    }

    /// Rich variant used by the L19 health center: component grouping,
    /// stable error codes and remediation hints.
    #[allow(clippy::too_many_arguments)]
    pub fn push_ex(
        &mut self,
        name: &str,
        status: &str,
        detail: impl Into<String>,
        component: &str,
        code: Option<&str>,
        recommendation: Option<&str>,
    ) {
        match status {
            "ok" => self.ok += 1,
            "warn" => self.warnings += 1,
            "error" => self.errors += 1,
            _ => {}
        }
        self.items.push(CheckItem {
            name: name.to_string(),
            status: status.to_string(),
            detail: detail.into(),
            component: component.to_string(),
            code: code.map(str::to_string),
            recommendation: recommendation.map(str::to_string),
        });
    }
}

// ---------------------------------------------------------------------------
// Launcher / system checks
// ---------------------------------------------------------------------------

/// Checks the launcher itself and the portable data layout. `user_root` is
/// the active user's directory (may not exist yet during onboarding).
pub fn system_checks(data_root: &Path, user_root: Option<&Path>) -> DiagnosticsReport {
    let mut r = DiagnosticsReport::new();

    // Data root writable?
    let probe = data_root.join(".diag-write-test");
    match fs::write(&probe, b"ok").and_then(|_| fs::remove_file(&probe)) {
        Ok(()) => r.push("Data-директория", "ok", data_root.display().to_string()),
        Err(e) => r.push("Data-директория", "error", format!("не доступна для записи: {e}")),
    }

    // Expected shared dirs.
    for name in ["libraries", "assets", "versions", "natives", "java", "users"] {
        let dir = data_root.join(name);
        if dir.is_dir() {
            r.push(&format!("Папка {name}/"), "ok", "есть");
        } else {
            r.push(&format!("Папка {name}/"), "warn", "отсутствует — будет создана при необходимости");
        }
    }

    // Active user data.
    match user_root {
        Some(root) if root.is_dir() => {
            let mut parts = Vec::new();
            for name in ["instances", "modpacks", "stats", "backups", "engine"] {
                if root.join(name).is_dir() {
                    parts.push(name);
                }
            }
            r.push(
                "Профиль пользователя",
                "ok",
                format!("{} ({}{})", root.display(), parts.join(", "), ""),
            );
        }
        _ => r.push("Профиль пользователя", "warn", "пользователь не выбран"),
    }

    // Java runtimes visible to the launcher.
    let java_dir = data_root.join("java");
    let mut found_java = false;
    if java_dir.is_dir() {
        for entry in walkdir::WalkDir::new(&java_dir).max_depth(3).into_iter().flatten() {
            let p = entry.path();
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if name == "java.exe" || name == "javaw.exe" {
                found_java = true;
                break;
            }
        }
    }
    if found_java {
        r.push("Java Runtime", "ok", "найден в data/java");
    } else {
        r.push(
            "Java Runtime",
            "warn",
            "не найдена в data/java — будет использоваться системная Java или требуется установка",
        );
    }

    // Session stats readable.
    let stats_dir = user_root.map(|u| u.join("stats").join("sessions"));
    match stats_dir {
        Some(dir) if dir.is_dir() => {
            let count = fs::read_dir(&dir)
                .map(|it| it.flatten().filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false)).count())
                .unwrap_or(0);
            r.push("Статистика сессий", "ok", format!("{count} записей"));
        }
        _ => r.push("Статистика сессий", "info", "нет данных"),
    }

    // Engine exe.
    match crate::engine::resolve_engine_exe() {
        Ok(p) => r.push("NextCraft Engine", "ok", p.display().to_string()),
        Err(e) => r.push("NextCraft Engine", "warn", e),
    }

    r
}

// ---------------------------------------------------------------------------
// World checks (read-only)
// ---------------------------------------------------------------------------

/// Lightweight structural check of a Minecraft world folder. Verifies what
/// can be verified cheaply and honestly: presence of level.dat, region
/// files exist and have plausible sizes/headers, playerdata readable, stats
/// JSON parses. It does NOT decompress chunks — deep corruption inside
/// region data requires the game or a dedicated tool.
pub fn world_checks(world_dir: &Path) -> DiagnosticsReport {
    let mut r = DiagnosticsReport::new();

    let level_dat = world_dir.join("level.dat");
    match fs::metadata(&level_dat) {
        Ok(m) if m.len() > 0 => r.push("level.dat", "ok", format!("{} байт", m.len())),
        Ok(_) => r.push("level.dat", "error", "файл пуст"),
        Err(_) => {
            r.push("level.dat", "error", "отсутствует — это не папка мира Minecraft");
            return r;
        }
    }

    // Region files.
    let region_dir = world_dir.join("region");
    let mut mca_count = 0u32;
    let mut bad_headers = 0u32;
    let mut region_bytes = 0u64;
    if region_dir.is_dir() {
        for entry in fs::read_dir(&region_dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("mca")).unwrap_or(false) {
                mca_count += 1;
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                region_bytes += size;
                // MCA header: 8192 bytes (1024 chunk offsets + timestamps).
                // A file smaller than that cannot be a valid region file.
                if size < 8192 {
                    bad_headers += 1;
                }
            }
        }
    }
    if mca_count == 0 {
        r.push("region/", "warn", "региональных файлов нет — мир может быть новым или пустым");
    } else if bad_headers > 0 {
        r.push(
            "region/",
            "warn",
            format!("{mca_count} файлов, {bad_headers} suspiciously small (<8 KiB)"),
        );
    } else {
        r.push("region/", "ok", format!("{mca_count} файлов, {:.1} MB", region_bytes as f64 / 1_048_576.0));
    }

    // Other dimensions.
    for (dir, label) in [("DIM-1", "Незер"), ("DIM1", "Край")] {
        let d = world_dir.join(dir);
        if d.is_dir() {
            r.push(label, "ok", format!("{}/ существует", dir));
        }
    }

    // playerdata.
    let playerdata = world_dir.join("playerdata");
    if playerdata.is_dir() {
        let n = fs::read_dir(&playerdata).map(|it| it.flatten().count()).unwrap_or(0);
        r.push("playerdata/", "ok", format!("{n} файлов"));
    } else {
        r.push("playerdata/", "info", "нет данных игроков");
    }

    // stats JSON parse check.
    let stats_dir = world_dir.join("stats");
    if stats_dir.is_dir() {
        let mut ok_files = 0u32;
        let mut bad_files = 0u32;
        for entry in fs::read_dir(&stats_dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            match fs::read(&p).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
                Some(_) => ok_files += 1,
                None => bad_files += 1,
            }
        }
        if bad_files > 0 {
            r.push("stats/", "warn", format!("{ok_files} ok, {bad_files} повреждённых JSON"));
        } else {
            r.push("stats/", "ok", format!("{ok_files} файлов"));
        }
    } else {
        r.push("stats/", "info", "статистика отсутствует");
    }

    // icon.
    r.push(
        "icon.png",
        if world_dir.join("icon.png").is_file() { "ok" } else { "info" },
        if world_dir.join("icon.png").is_file() { "есть" } else { "нет обложки" },
    );

    r
}
