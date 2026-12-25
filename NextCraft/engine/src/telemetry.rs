//! Телеметрия производительности: FPS, frame time, 1% low, CPU/RAM
//! процесса, draw calls, чанки. GPU usage в wgpu не экспонируется —
//! честно отчитываемся CPU-side метриками.

use std::collections::VecDeque;

pub struct Telemetry {
    /// Времена кадров за последнее окно (секунды).
    frame_times: VecDeque<f64>,
    window_start: std::time::Instant,
    frames_in_window: u64,
    /// История для 1% low — храним последние N миллисекунд.
    lows: Vec<f64>,
    last_report: std::time::Instant,
    pub report_interval: f64,
    sys: sysinfo::System,
    pid: sysinfo::Pid,
}

const LOWS_CAP: usize = 600; // ~10 сек при 60 fps

impl Telemetry {
    pub fn new() -> Self {
        Self {
            frame_times: VecDeque::with_capacity(2048),
            window_start: std::time::Instant::now(),
            frames_in_window: 0,
            lows: Vec::with_capacity(LOWS_CAP),
            last_report: std::time::Instant::now(),
            report_interval: 2.0,
            sys: sysinfo::System::new(),
            pid: sysinfo::Pid::from_u32(std::process::id()),
        }
    }

    /// Вызывается каждый кадр с длительностью кадра в секундах.
    pub fn frame(&mut self, dt: f64) {
        self.frame_times.push_back(dt);
        self.frames_in_window += 1;
        self.lows.push(dt * 1000.0);
        if self.lows.len() > LOWS_CAP {
            self.lows.remove(0);
        }
    }

    /// Пора ли печатать отчёт.
    pub fn should_report(&self) -> bool {
        self.last_report.elapsed().as_secs_f64() >= self.report_interval
    }

    /// Печатает строку телеметрии в stdout и сбрасывает окно.
    #[allow(clippy::too_many_arguments)]
    pub fn report(
        &mut self,
        draw_calls: u32,
        chunks_visible: usize,
        chunks_total: usize,
        gen_queue: usize,
        mesh_queue: usize,
        in_flight: usize,
        player_pos: glam::DVec3,
        bench_left: Option<f64>,
    ) {
        self.sys.refresh_process_specifics(
            self.pid,
            sysinfo::ProcessRefreshKind::new().with_cpu().with_memory(),
        );
        let (cpu, ram_mb) = self
            .sys
            .process(self.pid)
            .map(|p| (p.cpu_usage(), p.memory() as f64 / (1024.0 * 1024.0)))
            .unwrap_or((0.0, 0.0));

        let elapsed = self.window_start.elapsed().as_secs_f64();
        let fps = if elapsed > 0.0 { self.frames_in_window as f64 / elapsed } else { 0.0 };
        let avg_ms = if !self.frame_times.is_empty() {
            self.frame_times.iter().sum::<f64>() / self.frame_times.len() as f64 * 1000.0
        } else {
            0.0
        };
        // 1% low: среднее худших 1% времён кадров.
        let one_pct = (self.lows.len() / 100).max(1);
        let mut worst: Vec<f64> = self.lows.clone();
        worst.sort_by(|a, b| b.partial_cmp(a).unwrap());
        let low_ms = worst.iter().take(one_pct).sum::<f64>() / one_pct as f64;

        println!(
            "[telemetry] fps={fps:6.1} avg={avg_ms:5.2}ms 1%low={low_ms:5.2}ms \
             cpu={cpu:5.1}% ram={ram_mb:6.0}MB draws={draw_calls:4} \
             chunks={chunks_visible}/{chunks_total} gen_q={gen_queue} \
             mesh_q={mesh_queue} inflight={in_flight} \
             pos=({:.1},{:.1},{:.1}){}",
            player_pos.x,
            player_pos.y,
            player_pos.z,
            bench_left.map(|s| format!(" bench={s:.0}s")).unwrap_or_default(),
        );

        self.window_start = std::time::Instant::now();
        self.frames_in_window = 0;
        self.frame_times.clear();
        self.last_report = std::time::Instant::now();
    }

    /// Финальный отчёт для --bench: средний FPS за весь прогон.
    pub fn bench_summary(&self, total_frames: u64, elapsed_s: f64) -> String {
        let avg_ms = if !self.lows.is_empty() {
            self.lows.iter().sum::<f64>() / self.lows.len() as f64
        } else {
            0.0
        };
        let mut worst = self.lows.clone();
        worst.sort_by(|a, b| b.partial_cmp(a).unwrap());
        let one_pct = (worst.len() / 100).max(1);
        let low_ms = worst.iter().take(one_pct).sum::<f64>() / one_pct as f64;
        format!(
            "BENCH frames={total_frames} elapsed={elapsed_s:.2}s fps={:.1} avg_ms={:.2} 1%low_ms={:.2}",
            total_frames as f64 / elapsed_s,
            avg_ms,
            low_ms,
        )
    }
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}
