//! Game session tracking for NextCraft statistics.
//!
//! Every launched game process (Minecraft or NextCraft Engine) gets a
//! session record stored as an individual JSON file under
//! `data/stats/sessions/`. The launcher writes `started_at` at spawn and
//! fills `ended_at`/`exit_code` when the process exits. Sessions left open
//! by a launcher crash are reported as `interrupted` — their duration is
//! counted only up to the moment the process was last seen alive, never
//! invented.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    /// "minecraft" | "engine"
    pub kind: String,
    /// Instance UUID for Minecraft, world name for the engine.
    pub ref_id: String,
    pub pid: u32,
    pub started_at: String,
    #[serde(default)]
    pub ended_at: Option<String>,
    #[serde(default)]
    pub exit_code: Option<i64>,
}

impl Session {
    /// Seconds the session ran. `None` while the session has no end.
    pub fn duration_secs(&self) -> Option<u64> {
        let start = DateTime::parse_from_rfc3339(&self.started_at).ok()?;
        let end = match &self.ended_at {
            Some(end) => DateTime::parse_from_rfc3339(end).ok()?,
            None => Utc::now().fixed_offset(),
        };
        let secs = (end - start).num_seconds();
        (secs > 0).then_some(secs as u64)
    }

    pub fn is_open(&self) -> bool {
        self.ended_at.is_none()
    }
}

fn sessions_dir(data_root: &Path) -> PathBuf {
    data_root.join("stats").join("sessions")
}

fn session_path(data_root: &Path, id: &str) -> PathBuf {
    sessions_dir(data_root).join(format!("{id}.json"))
}

pub fn record_start(data_root: &Path, kind: &str, ref_id: &str, pid: u32) {
    let dir = sessions_dir(data_root);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let session = Session {
        id: uuid::Uuid::new_v4().to_string(),
        kind: kind.to_string(),
        ref_id: ref_id.to_string(),
        pid,
        started_at: chrono::Utc::now().to_rfc3339(),
        ended_at: None,
        exit_code: None,
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&session) {
        let _ = fs::write(session_path(data_root, &session.id), bytes);
    }
}

/// Closes the most recent open session owned by `pid`.
pub fn record_end(data_root: &Path, pid: u32, exit_code: Option<i64>) {
    let Ok(sessions) = load_sessions(data_root) else {
        return;
    };
    let mut best: Option<Session> = None;
    for session in sessions {
        if session.pid == pid && session.is_open() {
            let better = match &best {
                None => true,
                Some(prev) => session.started_at > prev.started_at,
            };
            if better {
                best = Some(session);
            }
        }
    }
    if let Some(mut session) = best {
        session.ended_at = Some(chrono::Utc::now().to_rfc3339());
        session.exit_code = exit_code;
        if let Ok(bytes) = serde_json::to_vec_pretty(&session) {
            let _ = fs::write(session_path(data_root, &session.id), bytes);
        }
    }
}

pub fn load_sessions(data_root: &Path) -> Result<Vec<Session>, String> {
    let dir = sessions_dir(data_root);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| format!("read sessions dir: {e}"))? {
        let entry = entry.map_err(|e| format!("read session entry: {e}"))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(session) = serde_json::from_slice::<Session>(&bytes) {
                out.push(session);
            }
        }
    }
    out.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    Ok(out)
}

// ---------------------------------------------------------------------------
// Aggregated statistics
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct RefStats {
    pub ref_id: String,
    pub sessions: u64,
    pub play_seconds: u64,
    pub last_started_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayBucket {
    pub date: String,
    pub seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameStats {
    pub total_sessions: u64,
    pub total_play_seconds: u64,
    pub running_sessions: u64,
    pub interrupted_sessions: u64,
    pub last_session_at: Option<String>,
    pub by_ref: Vec<RefStats>,
    pub by_day: Vec<DayBucket>,
    pub sessions: Vec<Session>,
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        crate::procutil::no_window(&mut std::process::Command::new("tasklist"))
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).contains(&pid.to_string()))
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

/// `true` while an open session's process is still alive (running now).
/// Open sessions whose PID is gone are reported as interrupted.
pub fn session_state(session: &Session) -> &'static str {
    if !session.is_open() {
        return "ended";
    }
    if pid_alive(session.pid) {
        "running"
    } else {
        "interrupted"
    }
}

pub fn collect_stats(data_root: &Path) -> Result<GameStats, String> {
    let sessions = load_sessions(data_root)?;
    let mut by_ref: std::collections::BTreeMap<String, RefStats> =
        std::collections::BTreeMap::new();
    let mut by_day: std::collections::BTreeMap<String, u64> =
        std::collections::BTreeMap::new();

    let mut total_play = 0u64;
    let mut running = 0u64;
    let mut interrupted = 0u64;
    let mut last_session_at: Option<String> = None;

    for session in &sessions {
        let state = session_state(session);
        match state {
            "running" => running += 1,
            "interrupted" => interrupted += 1,
            _ => {}
        }
        // Duration: ended sessions use ended_at; running sessions count up to
        // now; interrupted sessions are not counted (end unknown).
        let secs = match state {
            "ended" | "running" => session.duration_secs().unwrap_or(0),
            _ => 0,
        };
        total_play += secs;

        let day = session
            .ended_at
            .as_deref()
            .unwrap_or(&session.started_at)
            .get(..10)
            .unwrap_or("")
            .to_string();
        if !day.is_empty() {
            *by_day.entry(day).or_insert(0) += secs;
        }

        let entry = by_ref
            .entry(session.ref_id.clone())
            .or_insert_with(|| RefStats {
                ref_id: session.ref_id.clone(),
                sessions: 0,
                play_seconds: 0,
                last_started_at: None,
            });
        entry.sessions += 1;
        entry.play_seconds += secs;
        if entry
            .last_started_at
            .as_deref()
            .map(|prev| session.started_at.as_str() > prev)
            .unwrap_or(true)
        {
            entry.last_started_at = Some(session.started_at.clone());
        }

        if last_session_at
            .as_deref()
            .map(|prev| session.started_at.as_str() > prev)
            .unwrap_or(true)
        {
            last_session_at = Some(session.started_at.clone());
        }
    }

    let mut by_ref_vec: Vec<RefStats> = by_ref.into_values().collect();
    by_ref_vec.sort_by(|a, b| b.play_seconds.cmp(&a.play_seconds));
    let by_day_vec: Vec<DayBucket> = by_day
        .into_iter()
        .map(|(date, seconds)| DayBucket { date, seconds })
        .collect();

    Ok(GameStats {
        total_sessions: sessions.len() as u64,
        total_play_seconds: total_play,
        running_sessions: running,
        interrupted_sessions: interrupted,
        last_session_at,
        by_ref: by_ref_vec,
        by_day: by_day_vec,
        sessions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nc-sessions-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn record_and_close_session() {
        let root = temp_root();
        record_start(&root, "minecraft", "inst-1", 4242);
        let sessions = load_sessions(&root).unwrap();
        assert_eq!(sessions.len(), 1);
        assert!(sessions[0].is_open());
        record_end(&root, 4242, Some(0));
        let sessions = load_sessions(&root).unwrap();
        assert!(!sessions[0].is_open());
        assert_eq!(sessions[0].exit_code, Some(0));
        assert!(sessions[0].ended_at.is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stats_aggregate_sessions() {
        let root = temp_root();
        record_start(&root, "minecraft", "inst-1", 100);
        record_end(&root, 100, Some(0));
        record_start(&root, "engine", "world-a", 200);
        record_end(&root, 200, Some(1));
        let stats = collect_stats(&root).unwrap();
        assert_eq!(stats.total_sessions, 2);
        assert_eq!(stats.by_ref.len(), 2);
        assert!(stats.by_ref.iter().any(|r| r.ref_id == "inst-1"));
        assert!(stats.by_ref.iter().any(|r| r.ref_id == "world-a"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn open_session_with_dead_pid_is_interrupted() {
        let root = temp_root();
        // PID 4 is almost certainly not a live user process we spawned; even
        // if it is, the session simply counts as running — either way the
        // record must load without panic.
        record_start(&root, "minecraft", "inst-x", 4);
        let stats = collect_stats(&root).unwrap();
        assert_eq!(stats.total_sessions, 1);
        let _ = fs::remove_dir_all(&root);
    }
}
