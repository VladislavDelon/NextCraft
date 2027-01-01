//! NextCraft Engine integration: world management under
//! `<data>/engine/worlds/` and process launch/track for
//! `nextcraft-engine.exe`. No Minecraft/JVM involved — Engine runs as a
//! guest without any Microsoft authentication.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::paths;

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

/// `<data>/engine` — shared engine root: only the bundled exe lives here.
fn shared_engine_root() -> Result<PathBuf, String> {
    Ok(paths::data_root()?.join("engine"))
}

/// Per-user engine data root (`data/users/<id>/engine`) passed to the exe
/// via --data-root, so worlds/logs are isolated per account. Falls back to
/// the shared root before a user is selected.
pub fn engine_root() -> Result<PathBuf, String> {
    match crate::users::active_user_root() {
        Ok(root) => Ok(root.join("engine")),
        Err(_) => shared_engine_root(),
    }
}

pub fn worlds_dir() -> Result<PathBuf, String> {
    Ok(engine_root()?.join("worlds"))
}

fn logs_dir() -> Result<PathBuf, String> {
    Ok(engine_root()?.join("logs"))
}

fn world_dir(name: &str) -> Result<PathBuf, String> {
    Ok(worlds_dir()?.join(sanitize_world_name(name)?))
}

// ---------------------------------------------------------------------------
// World names
// ---------------------------------------------------------------------------

/// World names become directory names — keep them filesystem-safe while
/// allowing unicode letters (Cyrillic world names are fine).
pub fn sanitize_world_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("название мира не может быть пустым".to_string());
    }
    if name.chars().count() > 48 {
        return Err("название мира слишком длинное (максимум 48 символов)".to_string());
    }
    if name == "." || name == ".." || name.contains("..") {
        return Err("недопустимое название мира".to_string());
    }
    let ok = name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.'));
    if !ok {
        return Err(
            "название мира может содержать только буквы, цифры, пробел, '-' '_' '.'"
                .to_string(),
        );
    }
    Ok(name.to_string())
}

// ---------------------------------------------------------------------------
// Engine executable resolution
// ---------------------------------------------------------------------------

/// Candidate locations for nextcraft-engine.exe, in priority order:
/// 1. NEXTCRAFT_ENGINE_EXE env override;
/// 2. bundled/portable drop-in next to the launcher exe:
///    `<exe_dir>/engine/bin/nextcraft-engine.exe`;
/// 3. portable data drop-in: `<data>/engine/bin/nextcraft-engine.exe`;
/// 4. dev build: `NextCraft/engine/target/release/nextcraft-engine.exe`
///    (data root lives at NextCraft/launcher/src-tauri/target/<profile>/data,
///    so the engine is five levels up from `data`).
fn exe_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(custom) = std::env::var("NEXTCRAFT_ENGINE_EXE") {
        let custom = custom.trim();
        if !custom.is_empty() {
            out.push(PathBuf::from(custom));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("engine").join("bin").join("nextcraft-engine.exe"));
        }
    }
    if let Ok(root) = shared_engine_root() {
        out.push(root.join("bin").join("nextcraft-engine.exe"));
    }
    // Dev layout: data root is NextCraft/launcher/src-tauri/target/<profile>/data,
    // so the engine checkout is five levels up from `data`.
    if let Ok(data) = paths::data_root() {
        out.push(
            data.join("..")
                .join("..")
                .join("..")
                .join("..")
                .join("..")
                .join("engine")
                .join("target")
                .join("release")
                .join("nextcraft-engine.exe"),
        );
    }
    out
}

pub fn resolve_engine_exe() -> Result<PathBuf, String> {
    for candidate in exe_candidates() {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "nextcraft-engine.exe не найден. Проверьте установку NextCraft Launcher \
         или переустановите его — движок должен лежать в engine/bin рядом с лаунчером.\n\
         Проверенные пути:\n{}",
        exe_candidates()
            .iter()
            .map(|p| format!("  - {}", p.display()))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

// ---------------------------------------------------------------------------
// Worlds
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineWorldInfo {
    pub name: String,
    pub seed: u64,
    pub created_at: String,
    pub render_distance: Option<u32>,
    pub backend: Option<String>,
    /// Сколько NCE1-чанков сохранено на диске (прогресс мира).
    pub saved_chunks: u64,
    pub has_player_state: bool,
    /// Реальный размер папки мира в байтах.
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub exe_found: bool,
    pub exe_path: Option<String>,
    /// Все проверенные расположения exe — для диагностики, когда файл не найден.
    pub searched_paths: Vec<String>,
    pub data_dir: String,
    pub worlds_dir: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineLaunchInfo {
    pub world: String,
    pub pid: u32,
    pub exe_path: String,
    pub log_path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineGameStatus {
    pub world: String,
    pub running: bool,
    pub pid: Option<u32>,
    pub state: String,
    pub exit_code: Option<i32>,
    pub started_at: Option<String>,
    pub log_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateEngineWorldInput {
    pub name: String,
    /// Строка, чтобы принимать и числа, и "" (пусто = случайный seed).
    #[serde(default)]
    pub seed: Option<String>,
    #[serde(default)]
    pub render_distance: Option<u32>,
    #[serde(default)]
    pub backend: Option<String>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn random_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    nanos ^ ((std::process::id() as u64) << 32) ^ 0xA5A5_5A5A_DEAD_BEEF
}

fn parse_seed(raw: Option<&str>) -> Result<u64, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(random_seed()),
        Some(text) => text
            .parse::<u64>()
            .map_err(|_| "seed должен быть целым числом от 0 до 18446744073709551615".to_string()),
    }
}

fn count_files(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .count() as u64
        })
        .unwrap_or(0)
}

fn dir_size_bytes(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

pub fn list_worlds() -> Result<Vec<EngineWorldInfo>, String> {
    let root = worlds_dir()?;
    let mut worlds = Vec::new();
    if root.is_dir() {
        for entry in fs::read_dir(&root).map_err(|e| format!("read {}: {e}", root.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let manifest = path.join("world.json");
            let mut name = entry.file_name().to_string_lossy().to_string();
            let mut seed = 0u64;
            let mut created_at = String::new();
            let mut render_distance = None;
            let mut backend = None;
            if manifest.is_file() {
                if let Ok(text) = fs::read_to_string(&manifest) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                        if let Some(n) = v.get("name").and_then(|n| n.as_str()) {
                            name = n.to_string();
                        }
                        seed = v.get("seed").and_then(|s| s.as_u64()).unwrap_or(0);
                        created_at = v
                            .get("created_at")
                            .and_then(|c| c.as_str())
                            .unwrap_or("")
                            .to_string();
                        render_distance = v
                            .get("render_distance")
                            .and_then(|r| r.as_u64())
                            .map(|r| r as u32);
                        backend = v
                            .get("backend")
                            .and_then(|b| b.as_str())
                            .map(str::to_string);
                    }
                }
            }
            worlds.push(EngineWorldInfo {
                saved_chunks: count_files(&path.join("chunks")),
                has_player_state: path.join("player.json").is_file(),
                size_bytes: dir_size_bytes(&path),
                name,
                seed,
                created_at,
                render_distance,
                backend,
            });
        }
    }
    worlds.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(worlds)
}

pub fn world_exists(name: &str) -> Result<bool, String> {
    Ok(world_dir(name)?.is_dir())
}

pub fn create_world(input: &CreateEngineWorldInput) -> Result<EngineWorldInfo, String> {
    let name = sanitize_world_name(&input.name)?;
    let root = worlds_dir()?;
    fs::create_dir_all(&root).map_err(|e| format!("create {}: {e}", root.display()))?;
    let dir = root.join(&name);
    if dir.exists() {
        return Err(format!("мир «{name}» уже существует"));
    }
    let seed = parse_seed(input.seed.as_deref())?;
    let render_distance = input
        .render_distance
        .map(|v| v.clamp(2, 32));
    let backend = input
        .backend
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty() && *b != "auto")
        .map(str::to_string);
    let manifest = serde_json::json!({
        "name": name,
        "seed": seed,
        "version": 1,
        "created_at": format!("unix:{}", unix_now()),
        "render_distance": render_distance,
        "backend": backend,
    });
    fs::create_dir_all(dir.join("chunks"))
        .map_err(|e| format!("create {}: {e}", dir.display()))?;
    fs::write(
        dir.join("world.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .map_err(|e| format!("write world.json: {e}"))?;
    Ok(EngineWorldInfo {
        name,
        seed,
        created_at: format!("unix:{}", unix_now()),
        render_distance,
        backend,
        saved_chunks: 0,
        has_player_state: false,
        size_bytes: dir_size_bytes(&dir),
    })
}

pub fn delete_world(name: &str, confirm_name: &str) -> Result<(), String> {
    let name = sanitize_world_name(name)?;
    if confirm_name.trim() != name {
        return Err("имя мира для подтверждения не совпадает".to_string());
    }
    let dir = world_dir(&name)?;
    if !dir.is_dir() {
        return Err(format!("мир «{name}» не найден"));
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("delete {}: {e}", dir.display()))?;
    Ok(())
}

pub fn engine_status() -> EngineStatus {
    let exe = resolve_engine_exe().ok();
    EngineStatus {
        exe_found: exe.is_some(),
        exe_path: exe.map(|p| p.display().to_string()),
        searched_paths: exe_candidates()
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
        data_dir: engine_root()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        worlds_dir: worlds_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// Process tracking
// ---------------------------------------------------------------------------

struct EngineProc {
    child: Child,
    pid: u32,
    started_at: String,
    log_path: PathBuf,
}

#[derive(Clone, Default)]
pub struct EngineManager {
    inner: Arc<Mutex<HashMap<String, EngineProc>>>,
}

impl EngineManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn launch(
        &self,
        world_name: &str,
        render_distance: Option<u32>,
        backend: Option<String>,
    ) -> Result<EngineLaunchInfo, String> {
        let name = sanitize_world_name(world_name)?;
        if !world_exists(&name)? {
            return Err(format!("мир «{name}» не найден — создайте его сначала"));
        }
        // If a previous process for this world already exited, refresh()
        // drops it; a still-running one blocks a second launch.
        self.refresh(&name);
        {
            let map = self.inner.lock().expect("engine lock");
            if let Some(proc_) = map.get(&name) {
                // If still present after refresh it means running.
                return Err(format!("мир «{name}» уже запущен (PID {})", proc_.pid));
            }
        }

        let exe = resolve_engine_exe()?;
        let root = engine_root()?;
        fs::create_dir_all(logs_dir()?)
            .map_err(|e| format!("create logs dir: {e}"))?;
        let stamp = unix_now();
        let log_path = logs_dir()?
            .join(format!("engine-{name}-{stamp}.log"));
        let log_file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| format!("create log {}: {e}", log_path.display()))?;
        let log_err = log_file
            .try_clone()
            .map_err(|e| format!("clone log handle: {e}"))?;

        let mut cmd = Command::new(&exe);
        crate::procutil::no_window(&mut cmd);
        cmd.arg("--data-root")
            .arg(&root)
            .arg("--world")
            .arg(&name);
        if let Some(rd) = render_distance {
            cmd.arg("--render-distance").arg(rd.to_string());
        }
        if let Some(b) = backend.as_deref().map(str::trim).filter(|b| !b.is_empty() && *b != "auto") {
            cmd.arg("--backend").arg(b);
        }
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(log_err))
            .spawn()
            .map_err(|e| format!("failed to start {}: {e}", exe.display()))?;
        let pid = child.id();
        self.inner.lock().expect("engine lock").insert(
            name.clone(),
            EngineProc {
                child,
                pid,
                started_at: chrono::Utc::now().to_rfc3339(),
                log_path: log_path.clone(),
            },
        );
        if let Ok(root) = crate::users::active_user_root().or_else(|_| crate::paths::data_root()) {
            crate::sessions::record_start(&root, "engine", &name, pid);
        }
        crate::branding::brand_game_window(
            pid,
            &format!("NextCraft Engine — {}", name),
        );
        Ok(EngineLaunchInfo {
            world: name,
            pid,
            exe_path: exe.display().to_string(),
            log_path: log_path.display().to_string(),
        })
    }

    /// Polls try_wait for one world; removes finished entries.
    fn refresh(&self, world: &str) {
        let mut map = self.inner.lock().expect("engine lock");
        if let Some(proc_) = map.get_mut(world) {
            match proc_.child.try_wait() {
                Ok(Some(status)) => {
                    if let Ok(root) = crate::users::active_user_root().or_else(|_| crate::paths::data_root()) {
                        crate::sessions::record_end(
                            &root,
                            proc_.pid,
                            status.code().map(|c| c as i64),
                        );
                    }
                    crate::users::sync_account_data();
                    map.remove(world);
                }
                _ => {}
            }
        }
    }

    pub fn status(&self, world_name: &str) -> EngineGameStatus {
        let name = sanitize_world_name(world_name).unwrap_or_else(|_| world_name.to_string());
        self.refresh(&name);
        let map = self.inner.lock().expect("engine lock");
        match map.get(&name) {
            Some(proc_) => EngineGameStatus {
                world: name,
                running: true,
                pid: Some(proc_.pid),
                state: "running".to_string(),
                exit_code: None,
                started_at: Some(proc_.started_at.clone()),
                log_path: Some(proc_.log_path.display().to_string()),
            },
            None => EngineGameStatus {
                world: name,
                running: false,
                pid: None,
                state: "exited".to_string(),
                exit_code: None,
                started_at: None,
                log_path: None,
            },
        }
    }

    pub fn stop(&self, world_name: &str) -> Result<bool, String> {
        let name = sanitize_world_name(world_name)?;
        let mut map = self.inner.lock().expect("engine lock");
        match map.get_mut(&name) {
            Some(proc_) => {
                // Graceful first: WM_CLOSE lets the engine run its shutdown
                // path (world.save_all + player state). Fall back to kill.
                crate::branding::request_window_close(proc_.pid);
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                let mut status = None;
                while std::time::Instant::now() < deadline {
                    match proc_.child.try_wait() {
                        Ok(Some(exit)) => {
                            status = Some(exit);
                            break;
                        }
                        Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
                        Err(_) => break,
                    }
                }
                if status.is_none() {
                    let _ = proc_.child.kill();
                    status = proc_.child.wait().ok();
                }
                if let Ok(root) = crate::users::active_user_root().or_else(|_| crate::paths::data_root()) {
                    crate::sessions::record_end(
                        &root,
                        proc_.pid,
                        status.and_then(|s| s.code()).map(|c| c as i64),
                    );
                }
                crate::users::sync_account_data();
                map.remove(&name);
                Ok(true)
            }
            None => Ok(false),
        }
    }
}
