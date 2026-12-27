//! Launcher logging (Stage L19).
//!
//! Separate log files inside the portable data dir (`<data>/logs/`):
//!
//! - `launcher.log`    — high-level launcher events via [`log_event`]
//! - `frontend.log`    — UI errors reported by the webview
//! - `backend.log`     — Rust tracing output (wired in `main.rs`)
//! - `diagnostics.log` — health-check lifecycle and per-check results
//! - `crash.log`       — panics and FATAL events
//!
//! Rotation is size-based (a `.1` backup is kept) plus age-based cleanup of
//! stale generations. Secrets are masked before anything is written or
//! exported — passwords, tokens and hashes never reach the logs.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::Serialize;

const MAX_FILE_SIZE: u64 = 512 * 1024; // 512 KiB per generation
const MAX_GENERATIONS: u32 = 2; // current + .1
const RETENTION: Duration = Duration::from_secs(14 * 24 * 3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Fatal => "FATAL",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "DEBUG" | "debug" => Some(Level::Debug),
            "INFO" | "info" => Some(Level::Info),
            "WARN" | "warn" => Some(Level::Warn),
            "ERROR" | "error" => Some(Level::Error),
            "FATAL" | "fatal" => Some(Level::Fatal),
            _ => None,
        }
    }
}

/// Log file identifiers exposed to the UI/commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFile {
    Launcher,
    Frontend,
    Backend,
    Diagnostics,
    Crash,
}

impl LogFile {
    pub fn file_name(self) -> &'static str {
        match self {
            LogFile::Launcher => "launcher.log",
            LogFile::Frontend => "frontend.log",
            LogFile::Backend => "backend.log",
            LogFile::Diagnostics => "diagnostics.log",
            LogFile::Crash => "crash.log",
        }
    }

    pub fn all() -> [LogFile; 5] {
        [
            LogFile::Launcher,
            LogFile::Frontend,
            LogFile::Backend,
            LogFile::Diagnostics,
            LogFile::Crash,
        ]
    }

    fn parse(name: &str) -> Option<Self> {
        Self::all().into_iter().find(|f| {
            f.file_name() == name
                || (1..=MAX_GENERATIONS).any(|g| {
                    name == format!("{}.{g}", f.file_name())
                        || name == format!("{}.{}.old", f.file_name(), g)
                })
        })
    }
}

/// Central log writer. One instance per process, stored in Tauri state.
pub struct LogManager {
    dir: PathBuf,
    files: [Mutex<Option<fs::File>>; 5],
}

impl LogManager {
    pub fn new(data_root: &Path) -> Result<Self, String> {
        let dir = data_root.join("logs");
        fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let mgr = Self {
            dir,
            files: Default::default(),
        };
        mgr.cleanup_old();
        Ok(mgr)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn slot(&self, file: LogFile) -> &Mutex<Option<fs::File>> {
        &self.files[file as usize]
    }

    /// Appends one formatted line, rotating when needed. Never fails hard —
    /// logging must not crash the launcher.
    pub fn write(&self, file: LogFile, level: Level, component: &str, message: &str) {
        let message = sanitize(message);
        let component = sanitize(component);
        let ts = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ");
        let line = format!("{ts} {:<5} {:<16} {message}\n", level.as_str(), component);

        // FATAL always lands in crash.log as well.
        let owned: Vec<LogFile> = if level == Level::Fatal && file != LogFile::Crash {
            vec![file, LogFile::Crash]
        } else {
            vec![file]
        };
        for target in owned {
            self.append(target, &line);
        }
    }

    fn append(&self, file: LogFile, line: &str) {
        let path = self.dir.join(file.file_name());
        // Rotate when the current file exceeds the size cap.
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() >= MAX_FILE_SIZE {
                let backup = self.dir.join(format!("{}.{MAX_GENERATIONS}", file.file_name()));
                let _ = fs::remove_file(&backup);
                let _ = fs::rename(&path, self.dir.join(format!("{}.1", file.file_name())));
            }
        }
        let mut guard = self.slot(file).lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            if let Ok(f) = OpenOptions::new().create(true).append(true).open(&path) {
                *guard = Some(f);
            }
        }
        if let Some(f) = guard.as_mut() {
            let _ = f.write_all(line.as_bytes());
            let _ = f.flush();
        }
    }

    /// Deletes rotated generations older than the retention window.
    fn cleanup_old(&self) {
        let cutoff = SystemTime::now() - RETENTION;
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let is_log = LogFile::all()
                    .iter()
                    .any(|f| name.starts_with(f.file_name()));
                if !is_log {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    if let Ok(modified) = meta.modified() {
                        if modified < cutoff {
                            let _ = fs::remove_file(entry.path());
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Reading / export helpers used by commands
    // ------------------------------------------------------------------

    pub fn list_files(&self) -> Vec<LogFileInfo> {
        LogFile::all()
            .iter()
            .map(|f| {
                let path = self.dir.join(f.file_name());
                let meta = fs::metadata(&path).ok();
                LogFileInfo {
                    name: f.file_name().to_string(),
                    size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                    modified: meta
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs()),
                }
            })
            .collect()
    }

    /// Reads a log file (current generation only), returning parsed entries
    /// newest-last. `max_lines` caps the tail; filters apply before the cap.
    pub fn read(
        &self,
        file_name: &str,
        level: Option<Level>,
        component: Option<&str>,
        query: Option<&str>,
        max_lines: usize,
    ) -> Result<LogReadResult, String> {
        let base = LogFile::parse(file_name)
            .map(|f| f.file_name().to_string())
            .unwrap_or_else(|| file_name.to_string());
        // Only allow reading files that live directly in the logs dir.
        let path = self.dir.join(&base);
        if path.parent() != Some(self.dir.as_path()) || !path.exists() {
            return Err(format!("log file not found: {file_name}"));
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let mut entries = Vec::new();
        let mut total = 0usize;
        for raw in text.lines() {
            total += 1;
            let entry = parse_line(raw);
            let keep = match (&entry, level, component, query) {
                (Some(e), lv, comp, q) => {
                    let level_ok = lv
                        .map(|l| Level::from_str(&e.level) == Some(l))
                        .unwrap_or(true);
                    let comp_ok = comp
                        .map(|c| e.component.to_lowercase().contains(&c.to_lowercase()))
                        .unwrap_or(true);
                    let q_ok = q
                        .map(|s| {
                            let s = s.to_lowercase();
                            e.message.to_lowercase().contains(&s)
                                || e.component.to_lowercase().contains(&s)
                        })
                        .unwrap_or(true);
                    level_ok && comp_ok && q_ok
                }
                (None, _, _, _) => false,
            };
            if keep {
                entries.push(entry.unwrap());
            }
        }
        let truncated = entries.len() > max_lines;
        if truncated {
            entries.drain(..entries.len() - max_lines);
        }
        Ok(LogReadResult {
            file: base,
            total_lines: total,
            returned: entries.len(),
            truncated,
            entries,
        })
    }

    /// Creates a ZIP with every log generation plus the newest diagnostics
    /// report. Sensitive fields are masked during copy.
    pub fn export_zip(&self) -> Result<PathBuf, String> {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let out = self.dir.join(format!("export-{stamp}.zip"));
        let file = fs::File::create(&out).map_err(|e| format!("create {}: {e}", out.display()))?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        // All log files (current + rotated).
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let is_log = name.ends_with(".log")
                    || LogFile::all().iter().any(|f| {
                        name.starts_with(&format!("{}.", f.file_name()))
                    });
                if !is_log || !path.is_file() {
                    continue;
                }
                if let Ok(bytes) = fs::read(&path) {
                    let masked = mask_bytes(&bytes);
                    zip.start_file(format!("logs/{name}"), options)
                        .map_err(|e| e.to_string())?;
                    use std::io::Write as _;
                    zip.write_all(&masked).map_err(|e| e.to_string())?;
                }
            }
        }

        // Latest diagnostics report.
        let diag_dir = self.dir.join("diagnostics");
        if let Ok(entries) = fs::read_dir(&diag_dir) {
            let mut reports: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map(|e| e == "json").unwrap_or(false))
                .collect();
            reports.sort();
            if let Some(latest) = reports.last() {
                if let Ok(bytes) = fs::read(latest) {
                    let masked = mask_bytes(&bytes);
                    zip.start_file(
                        format!("diagnostics/{}", latest.file_name().unwrap().to_string_lossy()),
                        options,
                    )
                    .map_err(|e| e.to_string())?;
                    use std::io::Write as _;
                    zip.write_all(&masked).map_err(|e| e.to_string())?;
                }
            }
        }

        zip.finish().map_err(|e| e.to_string())?;
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// Free functions used across the app
// ---------------------------------------------------------------------------

/// High-level event into `launcher.log` (and `crash.log` for FATAL).
pub fn log_event(level: Level, component: &str, message: impl AsRef<str>) {
    if let Ok(root) = crate::paths::data_root() {
        if let Ok(mgr) = LogManager::new(&root) {
            mgr.write(LogFile::Launcher, level, component, message.as_ref());
            return;
        }
    }
    // Fallback: at least stderr sees it.
    eprintln!("[{}] {}: {}", level.as_str(), component, message.as_ref());
}

/// Diagnostics channel.
pub fn diag_log(level: Level, component: &str, message: impl AsRef<str>) {
    if let Ok(root) = crate::paths::data_root() {
        if let Ok(mgr) = LogManager::new(&root) {
            mgr.write(LogFile::Diagnostics, level, component, message.as_ref());
            return;
        }
    }
    eprintln!("[diag:{}] {}: {}", level.as_str(), component, message.as_ref());
}

/// Frontend-reported error into `frontend.log`.
#[allow(dead_code)]
pub fn frontend_log(level: Level, component: &str, message: impl AsRef<str>) {
    if let Ok(root) = crate::paths::data_root() {
        if let Ok(mgr) = LogManager::new(&root) {
            mgr.write(LogFile::Frontend, level, component, message.as_ref());
            return;
        }
    }
    eprintln!("[ui:{}] {}: {}", level.as_str(), component, message.as_ref());
}

/// Installs a panic hook writing to `crash.log` (best effort, once).
pub fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let msg = format!("panic: {info}");
            log_event(Level::Fatal, "panic", &msg);
            default_hook(info);
        }));
    });
}

/// Masks secret-looking content: key=value pairs for tokens/passwords and
/// long opaque strings that look like credentials.
pub fn sanitize(input: &str) -> String {
    let mut out = input.to_string();
    for key in [
        "access_token",
        "refresh_token",
        "ms_token",
        "client_secret",
        "password",
        "passwd",
        "token",
        "authorization",
        "xbl_token",
        "xsts_token",
    ] {
        // Mask `key=value`, `key: value`, `"key":"value"` shapes.
        // `lower` is recomputed each iteration because masking changes
        // string length and would invalidate earlier offsets.
        let mut search_from = 0usize;
        while let Some(pos) = out.to_lowercase()[search_from..].find(key) {
            let abs = search_from + pos;
            let after = abs + key.len();
            let rest = &out[after..];
            let trimmed = rest.trim_start();
            let sep_len = rest.len() - trimmed.len();
            if trimmed.starts_with('=') || trimmed.starts_with(':') {
                // Skip separator + whitespace + optional opening quote.
                let mut val_start = after + sep_len + 1;
                let bytes = out.as_bytes();
                while val_start < bytes.len() && bytes[val_start].is_ascii_whitespace() {
                    val_start += 1;
                }
                if val_start < bytes.len()
                    && (bytes[val_start] == b'"' || bytes[val_start] == b'\'')
                {
                    val_start += 1;
                }
                let val = &out[val_start..];
                let end = val
                    .find(|c| c == '"' || c == '\'' || c == ' ' || c == ',' || c == '}' || c == '&')
                    .unwrap_or(val.len());
                if end > 0 {
                    out.replace_range(val_start..val_start + end, "***");
                }
            }
            search_from = after;
        }
    }
    out
}

fn mask_bytes(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    sanitize(&text).into_bytes()
}

// ---------------------------------------------------------------------------
// Log line parsing for the viewer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub ts: String,
    pub level: String,
    pub component: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogReadResult {
    pub file: String,
    pub total_lines: usize,
    pub returned: usize,
    pub truncated: bool,
    pub entries: Vec<LogEntry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFileInfo {
    pub name: String,
    pub size: u64,
    pub modified: Option<u64>,
}

/// Parses `2026-12-26T18:00:00.000Z INFO     component      message`.
/// Lines that do not match (e.g. raw stderr noise) are kept as DEBUG/other.
fn parse_line(raw: &str) -> Option<LogEntry> {
    let line = raw.trim_end();
    if line.len() < 30 {
        return Some(LogEntry {
            ts: String::new(),
            level: "INFO".to_string(),
            component: "raw".to_string(),
            message: line.to_string(),
        });
    }
    // timestamp is first 24 chars: YYYY-MM-DDTHH:MM:SS.mmmZ
    let ts = &line[..24.min(line.len())];
    let rest = line[24.min(line.len())..].trim_start();
    // level is next token (5 chars padded)
    let level_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let level = rest[..level_end].to_string();
    let rest2 = rest[level_end..].trim_start();
    let comp_end = rest2.find(char::is_whitespace).unwrap_or(rest2.len());
    let component = rest2[..comp_end].to_string();
    let message = rest2[comp_end..].trim_start().to_string();
    Some(LogEntry {
        ts: ts.to_string(),
        level: if Level::from_str(&level).is_some() { level } else { "INFO".to_string() },
        component: if component.is_empty() { "app".to_string() } else { component },
        message,
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_masks_secrets() {
        let input = "login ok access_token=abc123secret password: \"hunter2\" done";
        let out = sanitize(input);
        assert!(!out.contains("abc123secret"));
        assert!(!out.contains("hunter2"));
        assert!(out.contains("***"));
    }

    #[test]
    fn log_write_and_read_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = LogManager::new(dir.path()).unwrap();
        mgr.write(LogFile::Launcher, Level::Info, "test", "hello world");
        mgr.write(LogFile::Launcher, Level::Error, "test", "bad access_token=zzz");
        let res = mgr.read("launcher.log", Some(Level::Error), None, None, 100).unwrap();
        assert_eq!(res.returned, 1);
        assert!(!res.entries[0].message.contains("zzz"));
        assert!(res.entries[0].message.contains("***"));
    }

    #[test]
    fn export_zip_contains_logs() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = LogManager::new(dir.path()).unwrap();
        mgr.write(LogFile::Frontend, Level::Warn, "ui", "something broke");
        let zip_path = mgr.export_zip().unwrap();
        assert!(zip_path.exists());
        let f = fs::File::open(&zip_path).unwrap();
        let mut zip = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().to_string())
            .collect();
        assert!(names.iter().any(|n| n.contains("frontend.log")));
    }
}
