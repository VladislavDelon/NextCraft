//! System Health Center (Stage L19).
//!
//! Runs the full launcher self-diagnostic in a background thread; the UI
//! polls [`HealthManager::status`] for progress. Checks are grouped into
//! components A–H from the spec and are strictly read-only — user game
//! files are never modified. Write probes use temporary files that are
//! deleted immediately.
//!
//! A finished run produces a JSON report under `<data>/logs/diagnostics/`
//! with launcher/OS/Java context plus every check item.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::Serialize;

use crate::diagnostics::{world_checks, CheckItem};
use crate::instances::{GameType, Instance, InstanceStore, LoaderType};
use crate::logging::{diag_log, Level as LogLevel};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    pub state: String, // "idle" | "running" | "done" | "cancelled" | "error"
    pub percent: u32,
    pub current_component: String,
    pub items: Vec<CheckItem>,
    pub ok: u32,
    pub warnings: u32,
    pub errors: u32,
    pub skipped: u32,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub report_path: Option<String>,
    pub error: Option<String>,
}

impl HealthStatus {
    fn idle() -> Self {
        Self {
            state: "idle".to_string(),
            percent: 0,
            current_component: String::new(),
            items: Vec::new(),
            ok: 0,
            warnings: 0,
            errors: 0,
            skipped: 0,
            started_at: None,
            finished_at: None,
            report_path: None,
            error: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReportSummary {
    pub file: String,
    pub checked_at: String,
    pub ok: u32,
    pub warnings: u32,
    pub errors: u32,
    pub total: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemContext {
    launcher_version: String,
    os: String,
    arch: String,
    total_ram_mb: u64,
    java: Vec<crate::java::JavaInfo>,
    data_root: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthReportFile {
    generated_at: String,
    context: SystemContext,
    state: String,
    ok: u32,
    warnings: u32,
    errors: u32,
    skipped: u32,
    items: Vec<CheckItem>,
}

// ---------------------------------------------------------------------------
// Manager
// ---------------------------------------------------------------------------

struct HealthRun {
    cancel: Arc<AtomicBool>,
    status: HealthStatus,
}

pub struct HealthManager {
    inner: Arc<Mutex<Option<HealthRun>>>,
}

impl HealthManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
        }
    }

    pub fn status(&self) -> HealthStatus {
        let guard = self.inner.lock().expect("health lock");
        guard
            .as_ref()
            .map(|run| run.status.clone())
            .unwrap_or_else(HealthStatus::idle)
    }

    /// Starts a run in a background thread; errors when one is in progress.
    pub fn start(&self, data_root: PathBuf) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().expect("health lock");
            if let Some(run) = guard.as_ref() {
                if run.status.state == "running" {
                    return Err("проверка уже выполняется".to_string());
                }
            }
            *guard = Some(HealthRun {
                cancel: Arc::new(AtomicBool::new(false)),
                status: HealthStatus {
                    state: "running".to_string(),
                    percent: 0,
                    current_component: String::new(),
                    items: Vec::new(),
                    ok: 0,
                    warnings: 0,
                    errors: 0,
                    skipped: 0,
                    started_at: Some(chrono::Utc::now().to_rfc3339()),
                    finished_at: None,
                    report_path: None,
                    error: None,
                },
            });
        }

        let inner = Arc::clone(&self.inner);
        std::thread::Builder::new()
            .name("health-check".to_string())
            .spawn(move || run_health(inner, data_root))
            .map_err(|e| format!("failed to spawn health thread: {e}"))?;
        diag_log(LogLevel::Info, "health", "system check started");
        Ok(())
    }

    pub fn cancel(&self) -> bool {
        let guard = self.inner.lock().expect("health lock");
        match guard.as_ref() {
            Some(run) if run.status.state == "running" => {
                run.cancel.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------

type Task = (
    &'static str, // component label shown in UI
    Box<dyn Fn(&Ctx, &mut Reporter) + Send>,
);

struct Ctx {
    data_root: PathBuf,
    /// (user_root, username)
    users: Vec<(PathBuf, String)>,
    /// instances grouped per user root
    instances: Vec<(PathBuf, Instance)>,
    /// (instance_id, world_name, world_dir)
    worlds: Vec<(String, String, PathBuf)>,
    /// detected java runtimes (filled lazily by the java group)
    java: Mutex<Option<Vec<crate::java::JavaInfo>>>,
}

struct Reporter<'a> {
    inner: &'a Arc<Mutex<Option<HealthRun>>>,
    cancel: Arc<AtomicBool>,
    total: usize,
    done: usize,
    component: String,
}

impl Reporter<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn item(&mut self, name: &str, status: &str, detail: impl Into<String>) {
        let component = self.component.clone();
        self.item_ex(name, status, detail, &component, None, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn item_ex(
        &mut self,
        name: &str,
        status: &str,
        detail: impl Into<String>,
        component: &str,
        code: Option<&str>,
        recommendation: Option<&str>,
    ) {
        let detail = detail.into();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(run) = guard.as_mut() {
                run.status.items.push(CheckItem {
                    name: name.to_string(),
                    status: status.to_string(),
                    detail: detail.clone(),
                    component: component.to_string(),
                    code: code.map(str::to_string),
                    recommendation: recommendation.map(str::to_string),
                });
                // Percent tracks completed *tasks*, not items — a single
                // task can emit many check items.
                run.status.percent = (self.done * 100 / self.total.max(1)) as u32;
                run.status.current_component = self.component.clone();
                recount(&mut run.status);
            }
        }
        diag_log(
            match status {
                "error" => LogLevel::Error,
                "warn" => LogLevel::Warn,
                _ => LogLevel::Info,
            },
            "health",
            format!("[{}] {} — {}", status, name, detail),
        );
    }

    /// Marks the current task as finished and advances progress.
    fn finish_task(&mut self) {
        self.done += 1;
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(run) = guard.as_mut() {
                run.status.percent = (self.done * 100 / self.total.max(1)) as u32;
            }
        }
    }
}

fn recount(status: &mut HealthStatus) {
    status.ok = 0;
    status.warnings = 0;
    status.errors = 0;
    status.skipped = 0;
    for item in &status.items {
        match item.status.as_str() {
            "ok" => status.ok += 1,
            "warn" => status.warnings += 1,
            "error" => status.errors += 1,
            "skip" => status.skipped += 1,
            _ => {}
        }
    }
}

fn run_health(inner: Arc<Mutex<Option<HealthRun>>>, data_root: PathBuf) {
    let started = Instant::now();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        execute_health(&inner, &data_root)
    }));

    let mut guard = inner.lock().expect("health lock");
    let Some(run) = guard.as_mut() else { return };
    let cancelled = run.cancel.load(Ordering::Relaxed);
    match outcome {
        Ok(Ok(report_path)) => {
            run.status.state = if cancelled { "cancelled" } else { "done" }.to_string();
            run.status.report_path = report_path;
            run.status.finished_at = Some(chrono::Utc::now().to_rfc3339());
            run.status.percent = 100;
            recount(&mut run.status);
        }
        Ok(Err(e)) => {
            run.status.state = "error".to_string();
            run.status.error = Some(e.clone());
            run.status.finished_at = Some(chrono::Utc::now().to_rfc3339());
            diag_log(LogLevel::Error, "health", format!("check failed: {e}"));
        }
        Err(_) => {
            run.status.state = "error".to_string();
            run.status.error = Some("internal panic during checks".to_string());
            run.status.finished_at = Some(chrono::Utc::now().to_rfc3339());
            diag_log(LogLevel::Fatal, "health", "check panicked");
        }
    }
    let (state, ok, warn, err, total_ms) = (
        run.status.state.clone(),
        run.status.ok,
        run.status.warnings,
        run.status.errors,
        started.elapsed().as_millis(),
    );
    drop(guard);
    diag_log(
        LogLevel::Info,
        "health",
        format!("check {state}: ok={ok} warn={warn} err={err} in {total_ms}ms"),
    );
}

fn execute_health(
    inner: &Arc<Mutex<Option<HealthRun>>>,
    data_root: &Path,
) -> Result<Option<String>, String> {
    // ---- Pre-scan: gather context for per-item checks (read-only). ----
    let users = collect_users(data_root);
    let mut instances = Vec::new();
    for (root, _) in &users {
        let store = InstanceStore::new(root.join("instances"));
        if let Ok(list) = store.list() {
            for inst in list {
                instances.push((root.clone(), inst));
            }
        }
    }
    let worlds = collect_worlds(data_root, &instances);

    let ctx = Ctx {
        data_root: data_root.to_path_buf(),
        users,
        instances,
        worlds,
        java: Mutex::new(None),
    };

    let tasks = build_tasks(&ctx);
    let total = tasks.len().max(1);
    let mut reporter = Reporter {
        inner,
        cancel: {
            let guard = inner.lock().expect("health lock");
            guard
                .as_ref()
                .map(|r| Arc::clone(&r.cancel))
                .unwrap_or_else(|| Arc::new(AtomicBool::new(false)))
        },
        total,
        done: 0,
        component: String::new(),
    };

    for (component, task) in tasks {
        if reporter.cancelled() {
            break;
        }
        reporter.component = component.to_string();
        // Announce the active component.
        if let Ok(mut guard) = inner.lock() {
            if let Some(run) = guard.as_mut() {
                run.status.current_component = component.to_string();
            }
        }
        task(&ctx, &mut reporter);
        reporter.finish_task();
    }

    // ---- Finalize: write JSON report. ----
    let guard = inner.lock().expect("health lock");
    let Some(run) = guard.as_ref() else {
        return Ok(None);
    };
    let status = run.status.clone();
    drop(guard);

    let java = ctx
        .java
        .lock()
        .expect("java lock")
        .clone()
        .unwrap_or_default();
    let sys = crate::system::detect();
    let report = HealthReportFile {
        generated_at: status.started_at.clone().unwrap_or_default(),
        context: SystemContext {
            launcher_version: env!("CARGO_PKG_VERSION").to_string(),
            os: sys.os.clone(),
            arch: std::env::consts::ARCH.to_string(),
            total_ram_mb: sys.total_ram_bytes / (1024 * 1024),
            java,
            data_root: data_root.display().to_string(),
        },
        state: status.state.clone(),
        ok: status.ok,
        warnings: status.warnings,
        errors: status.errors,
        skipped: status.skipped,
        items: status.items.clone(),
    };
    let path = save_report(data_root, &report)?;
    Ok(Some(path.display().to_string()))
}

// ---------------------------------------------------------------------------
// Context collection
// ---------------------------------------------------------------------------

fn collect_users(data_root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let users_dir = crate::users::users_dir(data_root);
    if let Ok(entries) = fs::read_dir(&users_dir) {
        for entry in entries.flatten() {
            let root = entry.path();
            if !root.is_dir() {
                continue;
            }
            let name = fs::read_to_string(root.join("user.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| {
                    v.get("username")
                        .and_then(|u| u.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| root.file_name().unwrap_or_default().to_string_lossy().to_string());
            out.push((root, name));
        }
    }
    out
}

fn collect_worlds(data_root: &Path, instances: &[(PathBuf, Instance)]) -> Vec<(String, String, PathBuf)> {
    let mut out = Vec::new();
    for (user_root, inst) in instances {
        if inst.game_type != GameType::MinecraftOriginal {
            continue;
        }
        let game_dir = user_root.join("instances").join(&inst.id).join(&inst.game_directory);
        let saves = game_dir.join("saves");
        if let Ok(entries) = fs::read_dir(&saves) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if dir.is_dir() {
                    out.push((inst.id.clone(), entry.file_name().to_string_lossy().to_string(), dir));
                }
            }
        }
    }
    // Engine worlds live under <user>/engine/worlds/<name>.
    for (user_root, _) in collect_users(data_root) {
        let worlds_dir = user_root.join("engine").join("worlds");
        if let Ok(entries) = fs::read_dir(&worlds_dir) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if dir.is_dir() {
                    out.push(("engine".to_string(), entry.file_name().to_string_lossy().to_string(), dir));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Task builders — one closure per check
// ---------------------------------------------------------------------------

fn build_tasks(ctx: &Ctx) -> Vec<Task> {
    let mut tasks: Vec<Task> = Vec::new();

    // ===== A. Launcher =====
    tasks.push((
        "Лаунчер",
        Box::new(|ctx, r| {
            match std::env::current_exe() {
                Ok(p) if p.exists() => r.item("Исполняемый файл", "ok", p.display().to_string()),
                Ok(p) => r.item("Исполняемый файл", "error", format!("не найден: {}", p.display())),
                Err(e) => r.item("Исполняемый файл", "error", e.to_string()),
            }
            // Data root writable probe (temp file, removed immediately).
            let probe = ctx.data_root.join(".health-write-test");
            match fs::write(&probe, b"ok").and_then(|_| fs::remove_file(&probe)) {
                Ok(()) => r.item("Запись в data/", "ok", "probe-файл создан и удалён"),
                Err(e) => r.item(
                    "Запись в data/",
                    "error",
                    format!("нет прав на запись: {e}"),
                ),
            }
            // Logs dir writable.
            let log_dir = ctx.data_root.join("logs");
            let probe = log_dir.join(".health-write-test");
            match fs::write(&probe, b"ok").and_then(|_| fs::remove_file(&probe)) {
                Ok(()) => r.item("Запись в logs/", "ok", "ok"),
                Err(e) => r.item("Запись в logs/", "warn", format!("нет прав на запись: {e}")),
            }
            // Config files parse.
            let mut bad = Vec::new();
            for (root, name) in &ctx.users {
                for file in ["user.json", "settings.json", "guest.json"] {
                    let p = root.join(file);
                    if p.exists() {
                        if let Ok(text) = fs::read_to_string(&p) {
                            if serde_json::from_str::<serde_json::Value>(&text).is_err() {
                                bad.push(format!("{name}/{file}"));
                            }
                        }
                    }
                }
            }
            if bad.is_empty() {
                r.item("Конфигурационные файлы", "ok", "user.json/settings.json парсятся".to_string());
            } else {
                r.item(
                    "Конфигурационные файлы",
                    "warn",
                    format!("не парсятся: {}", bad.join(", ")),
                );
            }
            // Recent backend errors from launcher.log.
            let log = ctx.data_root.join("logs").join("launcher.log");
            match tail_count_errors(&log, 200) {
                Ok(n) if n == 0 => r.item("Ошибки backend (launcher.log)", "ok", "нет ERROR за последние 200 строк"),
                Ok(n) => r.item("Ошибки backend (launcher.log)", "warn", format!("{n} ERROR за последние 200 строк")),
                Err(_) => r.item("Ошибки backend (launcher.log)", "info", "launcher.log отсутствует"),
            }
            // Frontend errors.
            let flog = ctx.data_root.join("logs").join("frontend.log");
            match tail_count_errors(&flog, 200) {
                Ok(0) | Err(_) => r.item("Ошибки frontend (frontend.log)", "ok", "нет записанных ошибок UI"),
                Ok(n) => r.item("Ошибки frontend (frontend.log)", "warn", format!("{n} ERROR/WARN за последние 200 строк")),
            }
        }),
    ));

    // ===== B. Storage =====
    tasks.push((
        "Хранилище данных",
        Box::new(|ctx, r| {
            if ctx.data_root.is_dir() {
                r.item("data/", "ok", ctx.data_root.display().to_string());
            } else {
                r.item("data/", "error", "директория отсутствует", );
                return;
            }
            // Per-user required subdirs.
            for (root, name) in &ctx.users {
                let mut missing = Vec::new();
                for sub in ["instances", "worlds", "modpacks", "stats", "backups", "engine"] {
                    if !root.join(sub).is_dir() {
                        missing.push(sub);
                    }
                }
                if missing.is_empty() {
                    r.item(&format!("Структура {name}"), "ok", "все каталоги на месте");
                } else {
                    r.item(
                        &format!("Структура {name}"),
                        "warn",
                        format!("нет каталогов: {}", missing.join(", ")),
                    );
                }
            }
            // Disk free space.
            match disk_free_gb(&ctx.data_root) {
                Ok(gb) if gb >= 5.0 => r.item("Свободное место", "ok", format!("{gb:.1} GB")),
                Ok(gb) if gb >= 1.0 => r.item("Свободное место", "warn", format!("{gb:.1} GB — рекомендуется больше 5 GB")),
                Ok(gb) => r.item("Свободное место", "error", format!("{gb:.1} GB — критически мало")),
                Err(e) => r.item("Свободное место", "info", e),
            }
        }),
    ));

    // ===== C. Java =====
    tasks.push((
        "Java",
        Box::new(|ctx, r| {
            let required_majors: Vec<u32> = ctx
                .instances
                .iter()
                .filter(|(_, i)| i.game_type == GameType::MinecraftOriginal)
                .filter_map(|(_, i)| i.minecraft_version.as_deref())
                .filter_map(|v| crate::java::required_java_major(v).ok())
                .collect();
            let needed = required_majors.iter().copied().max().unwrap_or(21);
            let java_dir = ctx.data_root.join("java");
            let found = crate::java::detect_java(&java_dir, needed);
            // Cache for Minecraft group compatibility notes.
            *ctx.java.lock().expect("java lock") = Some(found.clone());
            if found.is_empty() {
                r.item(
                    "Обнаружение Java",
                    "error",
                    "подходящая Java не найдена",
                );
                r.item_ex(
                    "Рекомендация",
                    "info",
                    "Установите Java через раздел «Java» или укажите путь в настройках конфигурации.",
                    "java",
                    Some("JAVA_NOT_FOUND"),
                    Some("Откройте «Java» → «Установить Java»"),
                );
                return;
            }
            let best = &found[0];
            r.item(
                "Java runtime",
                "ok",
                format!("{} (spec {}, {})", best.version, best.spec_version, best.source),
            );
            // Managed runtime in data/java.
            let managed = found.iter().any(|j| j.managed);
            r.item(
                "Managed runtime (data/java)",
                if managed { "ok" } else { "info" },
                if managed { "найден".to_string() } else { "не установлен — используется системная".to_string() },
            );
            // Compatibility per required major.
            for major in required_majors {
                let ok = found.iter().any(|j| j.spec_version >= major);
                r.item(
                    &format!("Совместимость с Java {major}+"),
                    if ok { "ok" } else { "error" },
                    if ok {
                        format!("{} кандидатов", found.iter().filter(|j| j.spec_version >= major).count())
                    } else {
                        "нет совместимой Java".to_string()
                    },
                );
            }
        }),
    ));

    // ===== D. Minecraft =====
    for idx in 0..ctx.instances.len() {
        let (user_root, inst) = ctx.instances[idx].clone();
        if inst.game_type != GameType::MinecraftOriginal {
            continue;
        }
        let name = inst.name.clone();
        let inst_id = inst.id.clone();
        tasks.push((
            "Minecraft",
            Box::new(move |ctx, r| {
                minecraft_checks(ctx, r, &user_root, &inst_id, &name);
            }),
        ));
    }

    // ===== E. Loaders / mods =====
    tasks.push((
        "Загрузчики и моды",
        Box::new(|ctx, r| {
            loader_checks(ctx, r);
        }),
    ));

    // ===== F. Engine =====
    tasks.push((
        "NextCraft Engine",
        Box::new(|ctx, r| {
            engine_checks(ctx, r);
        }),
    ));

    // ===== G. Users =====
    tasks.push((
        "Пользователи",
        Box::new(|ctx, r| {
            user_checks(ctx, r);
        }),
    ));

    // ===== H. Worlds =====
    for idx in 0..ctx.worlds.len() {
        let (inst_id, world, dir) = ctx.worlds[idx].clone();
        tasks.push((
            "Игровые миры",
            Box::new(move |_ctx, r| {
                let label = if inst_id == "engine" {
                    format!("Engine: {world}")
                } else {
                    format!("{world} ({inst_id})")
                };
                if inst_id == "engine" {
                    // Engine worlds store world.json + chunk files, not level.dat.
                    let meta = dir.join("world.json");
                    let chunks = dir.join("chunks");
                    let meta_ok = meta.is_file()
                        && fs::read_to_string(&meta)
                            .ok()
                            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                            .is_some();
                    let chunk_count = if chunks.is_dir() {
                        fs::read_dir(&chunks).map(|it| it.flatten().count()).unwrap_or(0)
                    } else {
                        0
                    };
                    let status = if meta_ok && chunk_count > 0 {
                        "ok"
                    } else if meta_ok {
                        "warn"
                    } else {
                        "error"
                    };
                    let detail = if meta_ok {
                        format!("world.json ok, {chunk_count} chunk-файлов")
                    } else {
                        "world.json отсутствует или повреждён".to_string()
                    };
                    r.item(&label, status, detail);
                    return;
                }
                let report = world_checks(&dir);
                let worst = report
                    .items
                    .iter()
                    .map(|i| i.status.as_str())
                    .fold("ok", |acc, s| {
                        let rank = |x: &str| match x {
                            "ok" => 0,
                            "info" => 0,
                            "warn" => 1,
                            "error" => 2,
                            _ => 0,
                        };
                        if rank(s) > rank(acc) { s } else { acc }
                    });
                let detail = report
                    .items
                    .iter()
                    .filter(|i| i.status == "warn" || i.status == "error")
                    .map(|i| format!("{}: {}", i.name, i.detail))
                    .collect::<Vec<_>>()
                    .join("; ");
                r.item(
                    &label,
                    worst,
                    if detail.is_empty() {
                        format!("{} проверок ok", report.items.len())
                    } else {
                        detail
                    },
                );
            }),
        ));
    }

    tasks
}

// ---------------------------------------------------------------------------
// Component check implementations
// ---------------------------------------------------------------------------

fn minecraft_checks(
    ctx: &Ctx,
    r: &mut Reporter,
    user_root: &Path,
    inst_id: &str,
    inst_name: &str,
) {
    let inst_dir = user_root.join("instances").join(inst_id);
    let inst_json = inst_dir.join("instance.json");
    if !inst_json.is_file() {
        r.item(&format!("{inst_name}: instance.json"), "error", "отсутствует");
        return;
    }
    let inst: Instance = match fs::read_to_string(&inst_json)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(i) => i,
        None => {
            r.item(&format!("{inst_name}: instance.json"), "error", "не парсится");
            return;
        }
    };
    if inst.status != crate::instances::InstanceStatus::Installed {
        r.item(
            &format!("{inst_name} ({})", inst.minecraft_version.as_deref().unwrap_or("?")),
            "skip",
            "не установлена — проверки пропущены",
        );
        return;
    }
    let mc_version = inst.minecraft_version.clone().unwrap_or_default();
    let game_dir = inst_dir.join(&inst.game_directory);

    // Game dir + version files (shared root).
    if game_dir.is_dir() {
        r.item(&format!("{inst_name}: game dir"), "ok", game_dir.display().to_string());
    } else {
        r.item(&format!("{inst_name}: game dir"), "error", "отсутствует");
    }
    let ver_dir = ctx.data_root.join("versions").join(&mc_version);
    let client_jar = ver_dir.join(format!("{mc_version}.jar"));
    if client_jar.is_file() {
        r.item(&format!("{inst_name}: client jar"), "ok", client_jar.display().to_string());
    } else {
        r.item(&format!("{inst_name}: client jar"), "error", format!("нет {}", client_jar.display()));
    }
    let version_json = ver_dir.join(format!("{mc_version}.json"));
    r.item(
        &format!("{inst_name}: version json"),
        if version_json.is_file() { "ok" } else { "error" },
        version_json.display().to_string(),
    );
    // Libraries count.
    let libs = ctx.data_root.join("libraries");
    let lib_count = if libs.is_dir() {
        walkdir::WalkDir::new(&libs)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file() && e.path().extension().map(|x| x == "jar").unwrap_or(false))
            .count()
    } else {
        0
    };
    r.item(
        &format!("{inst_name}: libraries"),
        if lib_count > 0 { "ok" } else { "error" },
        format!("{lib_count} jar-файлов"),
    );
    // Assets.
    let assets = ctx.data_root.join("assets");
    let indexes = assets.join("indexes");
    let obj_count = if indexes.is_dir() {
        fs::read_dir(&indexes).map(|it| it.flatten().count()).unwrap_or(0)
    } else {
        0
    };
    r.item(
        &format!("{inst_name}: assets"),
        if obj_count > 0 { "ok" } else { "warn" },
        format!("{obj_count} asset-индексов"),
    );
    // Loader-specific profile for modded instances.
    match inst.loader_type {
        Some(LoaderType::Fabric) | Some(LoaderType::NeoForge) => {
            let loader_ok = game_dir.join("config").is_dir() || libs.is_dir();
            r.item(
                &format!("{inst_name}: загрузчик"),
                if loader_ok { "ok" } else { "warn" },
                format!("{:?} — файлы загрузчика в libraries/versions", inst.loader_type),
            );
        }
        _ => {}
    }
    // Java compatibility for this instance.
    if let Some(java) = ctx.java.lock().expect("java lock").clone() {
        if let Ok(major) = crate::java::required_java_major(&mc_version) {
            let ok = java.iter().any(|j| j.spec_version >= major);
            r.item(
                &format!("{inst_name}: Java {major}+"),
                if ok { "ok" } else { "error" },
                if ok { "совместимая Java найдена".to_string() } else { "нет совместимой Java".to_string() },
            );
        }
    }
}

fn loader_checks(ctx: &Ctx, r: &mut Reporter) {
    let mut checked = 0usize;
    for (user_root, inst) in &ctx.instances {
        if inst.game_type != GameType::MinecraftOriginal {
            continue;
        }
        checked += 1;
        let inst_dir = user_root.join("instances").join(&inst.id);
        let mods_path = crate::mods::mods_dir(user_root, inst)
            .unwrap_or_else(|_| inst_dir.join(&inst.game_directory).join("mods"));
        let jar_count = if mods_path.is_dir() {
            fs::read_dir(&mods_path)
                .map(|it| {
                    it.flatten()
                        .filter(|e| e.path().extension().map(|x| x == "jar").unwrap_or(false))
                        .count()
                })
                .unwrap_or(0)
        } else {
            0
        };
        r.item(
            &format!("{}: mods/", inst.name),
            if mods_path.is_dir() { "ok" } else { "warn" },
            format!("{jar_count} jar"),
        );
        // Duplicate mod ids + missing dependencies (same rules as the UI).
        match crate::mods::list_mods(user_root, inst) {
            Ok(list) => {
                let mut by_id: std::collections::HashMap<String, &crate::mods::InstalledMod> =
                    std::collections::HashMap::new();
                let mut dups = Vec::new();
                for m in &list {
                    if let Some(id) = &m.mod_id {
                        let key = id.to_lowercase();
                        if by_id.insert(key.clone(), m).is_some() {
                            dups.push(id.clone());
                        }
                    }
                }
                dups.sort();
                dups.dedup();
                if !dups.is_empty() {
                    r.item(
                        &format!("{}: дубликаты модов", inst.name),
                        "warn",
                        format!("{}", dups.join(", ")),
                    );
                }
                let mut missing = Vec::new();
                let mut disabled_deps = Vec::new();
                for m in &list {
                    if !m.enabled {
                        continue;
                    }
                    for dep in &m.depends {
                        let key = dep.to_lowercase();
                        match by_id.get(&key) {
                            None => missing.push(dep.clone()),
                            Some(t) if !t.enabled => disabled_deps.push(format!("{dep} (отключён)")),
                            _ => {}
                        }
                    }
                }
                missing.sort();
                missing.dedup();
                if !missing.is_empty() {
                    r.item(
                        &format!("{}: отсутствующие зависимости", inst.name),
                        "warn",
                        missing.join(", "),
                    );
                }
                if !disabled_deps.is_empty() {
                    r.item(
                        &format!("{}: отключённые зависимости", inst.name),
                        "warn",
                        disabled_deps.join(", "),
                    );
                }
                if dups.is_empty() && missing.is_empty() && disabled_deps.is_empty() {
                    r.item(&format!("{}: моды", inst.name), "ok", format!("{} модов, проблем не найдено", list.len()));
                }
            }
            Err(e) => r.item(&format!("{}: моды", inst.name), "warn", e),
        }
    }
    if checked == 0 {
        r.item("Моды", "info", "игровых конфигураций нет — проверка не требуется");
    }
}

fn engine_checks(ctx: &Ctx, r: &mut Reporter) {
    match crate::engine::resolve_engine_exe() {
        Ok(p) if p.is_file() => r.item("Engine executable", "ok", p.display().to_string()),
        Ok(p) => r.item("Engine executable", "error", format!("не найден: {}", p.display())),
        Err(e) => r.item("Engine executable", "warn", e),
    }
    // Worlds dirs per user.
    let mut total_worlds = 0usize;
    let mut bad_meta = 0usize;
    for (root, name) in &ctx.users {
        let dir = root.join("engine").join("worlds");
        if !dir.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let wdir = entry.path();
                if !wdir.is_dir() {
                    continue;
                }
                total_worlds += 1;
                let meta = wdir.join("world.json");
                if meta.is_file() {
                    if fs::read_to_string(&meta)
                        .ok()
                        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                        .is_none()
                    {
                        bad_meta += 1;
                    }
                } else {
                    bad_meta += 1;
                }
            }
        }
        let _ = name;
    }
    if total_worlds == 0 {
        r.item("Миры Engine", "info", "миров нет");
    } else if bad_meta > 0 {
        r.item("Миры Engine", "warn", format!("{total_worlds} миров, {bad_meta} с проблемами метаданных"));
    } else {
        r.item("Миры Engine", "ok", format!("{total_worlds} миров, метаданные валидны"));
    }
}

fn user_checks(ctx: &Ctx, r: &mut Reporter) {
    if ctx.users.is_empty() {
        r.item("Учётные записи", "warn", "пользователей нет — пройдите настройку");
        return;
    }
    // current.json must point to an existing user.
    let current = ctx
        .data_root
        .join("users")
        .join("current.json");
    let current_ok = fs::read_to_string(&current)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("user_id").and_then(|u| u.as_str()).map(str::to_string));
    match current_ok {
        Some(id) if ctx.users.iter().any(|(root, _)| root.ends_with(&id)) => {
            r.item("Текущий пользователь", "ok", id);
        }
        Some(id) => r.item("Текущий пользователь", "warn", format!("current.json → {id}, но пользователь не найден")),
        None => r.item("Текущий пользователь", "info", "не выбран (онбординг или гость)"),
    }
    for (root, name) in &ctx.users {
        let mut problems = Vec::new();
        // user.json must contain a password hash, never plaintext.
        if let Ok(text) = fs::read_to_string(root.join("user.json")) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if v.get("password").is_some() {
                    problems.push("user.json содержит поле password (должен быть только хеш)".to_string());
                }
                let is_guest = v.get("isGuest").and_then(|g| g.as_bool()).unwrap_or(false);
                let has_hash = v.get("passwordHash").is_some()
                    || v.get("password_hash").is_some()
                    || v.get("hash").is_some();
                if !has_hash && !is_guest {
                    problems.push("нет хеша пароля".to_string());
                }
            }
        }
        // Isolation: each user has own instances dir.
        if !root.join("instances").is_dir() {
            problems.push("нет instances/".to_string());
        }
        if problems.is_empty() {
            r.item(&format!("Пользователь {name}"), "ok", root.display().to_string());
        } else {
            r.item(&format!("Пользователь {name}"), "warn", problems.join("; "));
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn tail_count_errors(path: &Path, max_lines: usize) -> Result<usize, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    Ok(lines[start..]
        .iter()
        .filter(|l| l.contains(" ERROR ") || l.contains(" FATAL ") || l.contains(" WARN "))
        .count())
}

#[cfg(windows)]
fn disk_free_gb(path: &Path) -> Result<f64, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free: u64 = 0;
    unsafe {
        if GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
            return Err("GetDiskFreeSpaceExW failed".to_string());
        }
    }
    Ok(free as f64 / 1_073_741_824.0)
}

#[cfg(not(windows))]
fn disk_free_gb(_path: &Path) -> Result<f64, String> {
    Err("not supported".to_string())
}

fn save_report(data_root: &Path, report: &HealthReportFile) -> Result<PathBuf, String> {
    let dir = data_root.join("logs").join("diagnostics");
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let path = dir.join(format!("report-{stamp}.json"));
    let text = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(path)
}

/// Lists saved reports (newest first, capped).
pub fn list_reports(data_root: &Path) -> Vec<HealthReportSummary> {
    let dir = data_root.join("logs").join("diagnostics");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .map(|it| {
            it.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map(|e| e == "json").unwrap_or(false))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.reverse();
    files
        .into_iter()
        .take(50)
        .filter_map(|p| {
            let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&p).ok()?).ok()?;
            Some(HealthReportSummary {
                file: p.file_name()?.to_string_lossy().to_string(),
                checked_at: v.get("generatedAt")?.as_str()?.to_string(),
                ok: v.get("ok")?.as_u64()? as u32,
                warnings: v.get("warnings")?.as_u64()? as u32,
                errors: v.get("errors")?.as_u64()? as u32,
                total: v.get("items")?.as_array()?.len() as u32,
            })
        })
        .collect()
}

/// Reads one saved report by file name (no path traversal).
pub fn read_report(data_root: &Path, file: &str) -> Result<serde_json::Value, String> {
    if file.contains(['/', '\\']) || file.contains("..") || !file.ends_with(".json") {
        return Err("invalid report name".to_string());
    }
    let path = data_root.join("logs").join("diagnostics").join(file);
    let text = fs::read_to_string(&path).map_err(|e| format!("read report: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("parse report: {e}"))
}
