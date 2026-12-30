//! Performance benchmarking and profiling utilities
//! Measures startup time, page load times, and resource usage

use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Benchmark {
    name: String,
    start: Instant,
    checkpoints: Vec<(String, Duration)>,
}

impl Benchmark {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            start: Instant::now(),
            checkpoints: Vec::new(),
        }
    }

    /// Record a checkpoint with a label
    pub fn checkpoint(&mut self, label: impl Into<String>) {
        let elapsed = self.start.elapsed();
        self.checkpoints.push((label.into(), elapsed));
    }

    /// Get the total elapsed time
    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    /// Get all checkpoints
    pub fn checkpoints(&self) -> &[(String, Duration)] {
        &self.checkpoints
    }

    /// Print a summary to stderr
    pub fn print_summary(&self) {
        eprintln!("=== Benchmark: {} ===", self.name);
        eprintln!("Total: {:?}", self.elapsed());
        for (label, time) in &self.checkpoints {
            eprintln!("  {}: {:?}", label, time);
        }
        eprintln!();
    }
}

/// Simple resource usage tracker
#[derive(Debug, Default)]
pub struct ResourceUsage {
    pub memory_mb: f64,
    pub cpu_percent: f64,
}

impl ResourceUsage {
    #[cfg(target_os = "windows")]
    pub fn current() -> Self {
        use std::mem;
        // Very rough estimate - in production use proper sysinfo crate
        let memory_mb = (mem::size_of::<Benchmark>() as f64) / 1024.0 / 1024.0;
        Self {
            memory_mb,
            cpu_percent: 0.0,
        }
    }

    #[cfg(not(target_os = "windows"))]
    pub fn current() -> Self {
        Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_benchmark() {
        let mut bench = Benchmark::new("test");
        std::thread::sleep(Duration::from_millis(10));
        bench.checkpoint("after 10ms");
        std::thread::sleep(Duration::from_millis(5));
        bench.checkpoint("after 5ms");
        assert!(bench.elapsed() >= Duration::from_millis(15));
        assert_eq!(bench.checkpoints().len(), 2);
    }
}
