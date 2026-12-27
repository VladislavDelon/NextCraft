//! Multithreaded worker pool for chunk generation and loading.
//!
//! Replaces the single-threaded Worker with a pool of N worker threads
//! that process chunk generation/load jobs in parallel. Results are sent
//! back through a single channel to the main thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use crate::world::{CHUNK_BLOCKS, ChunkPos, gen, save};

/// Priority levels for chunk jobs — closer to player = higher priority.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Priority {
    Critical = 0,  // Player position, immediate need
    High = 1,      // Very close chunks
    Normal = 2,    // Regular streaming
    Low = 3,       // Pre-fetch / background
}

/// A job for the worker pool.
#[derive(Clone, Debug)]
pub struct ChunkJob {
    pub pos: ChunkPos,
    pub priority: Priority,
    /// If true, try loading from disk first; otherwise generate fresh.
    pub try_load: bool,
}

/// Result from a worker thread.
#[derive(Clone)]
pub struct ChunkResult {
    pub pos: ChunkPos,
    pub blocks: Box<[u8]>,
    pub generated: bool,
    pub elapsed_ns: u128,
    pub worker_id: usize,
}

/// Worker pool configuration.
#[derive(Clone, Debug)]
pub struct WorkerPoolConfig {
    /// Number of worker threads (0 = auto-detect CPU cores).
    pub threads: usize,
    /// Maximum jobs in queue before backpressure.
    pub max_queue_size: usize,
    /// Whether to try loading from disk before generating.
    pub try_load_from_disk: bool,
}

impl Default for WorkerPoolConfig {
    fn default() -> Self {
        Self {
            threads: 0, // auto
            max_queue_size: 4096,
            try_load_from_disk: true,
        }
    }
}

/// Shared state for the worker pool.
struct PoolState {
    /// Jobs waiting to be processed.
    pending: Mutex<Vec<ChunkJob>>,
    /// Whether the pool should shutdown.
    shutdown: AtomicBool,
    /// Total jobs submitted (for stats).
    submitted: AtomicUsize,
    /// Total jobs completed (for stats).
    completed: AtomicUsize,
    /// Jobs currently in flight.
    in_flight: AtomicUsize,
    /// World directory for loading chunks.
    world_dir: PathBuf,
    /// World seed for generation.
    seed: u64,
    /// Maximum jobs allowed in the pending queue.
    max_queue_size: usize,
    /// Whether workers try disk load before generating.
    try_load_from_disk: bool,
}

/// A worker thread handle.
struct Worker {
    id: usize,
    handle: Option<thread::JoinHandle<()>>,
}

/// The worker pool itself.
pub struct WorkerPool {
    state: Arc<PoolState>,
    workers: Vec<Worker>,
    result_tx: mpsc::Sender<ChunkResult>,
    pub result_rx: mpsc::Receiver<ChunkResult>,
    /// Track in-flight jobs to prevent duplicate generation.
    in_flight: Arc<Mutex<HashMap<ChunkPos, Priority>>>,
}

impl WorkerPool {
    /// Create a new worker pool with the given configuration.
    pub fn new(world_dir: PathBuf, seed: u64, config: WorkerPoolConfig) -> Self {
        let num_threads = if config.threads == 0 {
            // Auto-detect: use available parallelism, but cap at reasonable max
            thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .min(8) // Don't spawn too many threads
        } else {
            config.threads
        };

        let (result_tx, result_rx) = mpsc::channel::<ChunkResult>();
        let state = Arc::new(PoolState {
            pending: Mutex::new(Vec::new()),
            shutdown: AtomicBool::new(false),
            submitted: AtomicUsize::new(0),
            completed: AtomicUsize::new(0),
            in_flight: AtomicUsize::new(0),
            world_dir: world_dir.clone(),
            seed,
            max_queue_size: config.max_queue_size,
            try_load_from_disk: config.try_load_from_disk,
        });

        let in_flight = Arc::new(Mutex::new(HashMap::new()));
        let mut workers = Vec::with_capacity(num_threads);

        for id in 0..num_threads {
            let state = Arc::clone(&state);
            let result_tx = result_tx.clone();
            let in_flight = Arc::clone(&in_flight);
            let world_dir = world_dir.clone();
            let seed = seed;
            let try_load = state.try_load_from_disk;

            let handle = thread::Builder::new()
                .name(format!("chunk-worker-{id}"))
                .spawn(move || {
                    worker_loop(id, state, result_tx, in_flight, world_dir, seed, try_load);
                })
                .expect("failed to spawn worker thread");

            workers.push(Worker {
                id,
                handle: Some(handle),
            });
        }

        Self {
            state,
            workers,
            result_tx,
            result_rx,
            in_flight,
        }
    }

    /// Submit a chunk job to the pool.
    /// Returns false if the job is already in flight or queue is full.
    pub fn submit(&mut self, job: ChunkJob) -> bool {
        // Check if already in flight
        {
            let mut in_flight = self.in_flight.lock().unwrap();
            if in_flight.contains_key(&job.pos) {
                return false; // Already being processed
            }
            in_flight.insert(job.pos, job.priority);
        }

        // Check queue size
        {
            let pending = self.state.pending.lock().unwrap();
            if pending.len() >= self.state.max_queue_size {
                self.in_flight.lock().unwrap().remove(&job.pos);
                return false;
            }
        }

        {
            let mut pending = self.state.pending.lock().unwrap();
            // Insert sorted by priority (lower = higher priority)
            let insert_pos = pending
                .iter()
                .position(|j| j.priority > job.priority)
                .unwrap_or(pending.len());
            pending.insert(insert_pos, job);
        }

        self.state.submitted.fetch_add(1, Ordering::Relaxed);
        self.state.in_flight.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Mark a job as completed (called when result is received).
    pub fn complete(&mut self, pos: ChunkPos) {
        self.in_flight.lock().unwrap().remove(&pos);
        self.state.in_flight.fetch_sub(1, Ordering::Relaxed);
        self.state.completed.fetch_add(1, Ordering::Relaxed);
    }

    /// Check if a chunk is currently being processed.
    pub fn is_in_flight(&self, pos: ChunkPos) -> bool {
        self.in_flight.lock().unwrap().contains_key(&pos)
    }

    /// Get statistics about the pool.
    pub fn stats(&self) -> PoolStats {
        PoolStats {
            submitted: self.state.submitted.load(Ordering::Relaxed),
            completed: self.state.completed.load(Ordering::Relaxed),
            in_flight: self.state.in_flight.load(Ordering::Relaxed),
            queue_size: self.state.pending.lock().unwrap().len(),
            threads: self.workers.len(),
        }
    }

    /// Shutdown the pool gracefully.
    pub fn shutdown(&mut self) {
        self.state.shutdown.store(true, Ordering::SeqCst);

        // Wait for all workers to finish
        for worker in &mut self.workers {
            if let Some(handle) = worker.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Statistics about the worker pool.
#[derive(Clone, Debug)]
pub struct PoolStats {
    pub submitted: usize,
    pub completed: usize,
    pub in_flight: usize,
    pub queue_size: usize,
    pub threads: usize,
}

/// Worker thread main loop.
fn worker_loop(
    worker_id: usize,
    state: Arc<PoolState>,
    result_tx: mpsc::Sender<ChunkResult>,
    in_flight: Arc<Mutex<HashMap<ChunkPos, Priority>>>,
    world_dir: PathBuf,
    seed: u64,
    try_load: bool,
) {
    loop {
        // Check for shutdown
        if state.shutdown.load(Ordering::SeqCst) {
            break;
        }

        // Get next job
        let job = {
            let mut pending = state.pending.lock().unwrap();
            if pending.is_empty() {
                // No jobs, wait a bit and try again
                drop(pending);
                thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
            pending.remove(0) // Highest priority (front of queue)
        };

        // Process the job
        let start = std::time::Instant::now();
        let (blocks, generated) = process_job(&job, &world_dir, seed, try_load);
        let elapsed_ns = start.elapsed().as_nanos();

        // Send result
        let result = ChunkResult {
            pos: job.pos,
            blocks,
            generated,
            elapsed_ns,
            worker_id,
        };

        if result_tx.send(result).is_err() {
            // Receiver dropped, shutdown
            break;
        }

        // Mark as completed
        in_flight.lock().unwrap().remove(&job.pos);
        state.completed.fetch_add(1, Ordering::Relaxed);
        state.in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Process a single chunk job.
fn process_job(
    job: &ChunkJob,
    world_dir: &PathBuf,
    seed: u64,
    try_load: bool,
) -> (Box<[u8]>, bool) {
    // Per-job flag wins; fall back to pool-level default.
    let try_load = try_load && job.try_load;
    // Try loading from disk first if enabled
    if try_load {
        if let Some(data) = save::load_chunk(world_dir, job.pos.x, job.pos.z) {
            return (data.into_boxed_slice(), false);
        }
    }

    // Generate new chunk
    let mut blocks = vec![0u8; CHUNK_BLOCKS];
    gen::generate_chunk(job.pos.x, job.pos.z, seed, &mut blocks);
    (blocks.into_boxed_slice(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_pool_basic() {
        let temp_dir = std::env::temp_dir().join(format!("nce-pool-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let mut pool = WorkerPool::new(
            temp_dir.clone(),
            42,
            WorkerPoolConfig {
                threads: 2,
                max_queue_size: 100,
                try_load_from_disk: false,
            },
        );

        // Submit some jobs
        for i in 0..10 {
            let job = ChunkJob {
                pos: ChunkPos { x: i, z: 0 },
                priority: Priority::Normal,
                try_load: false,
            };
            assert!(pool.submit(job));
        }

        // Wait for results
        let mut results = Vec::new();
        let start = std::time::Instant::now();
        while results.len() < 10 && start.elapsed().as_secs() < 5 {
            if let Ok(result) = pool.result_rx.try_recv() {
                let pos = result.pos;
                pool.complete(pos);
                results.push(result);
            } else {
                thread::sleep(std::time::Duration::from_millis(10));
            }
        }

        assert_eq!(results.len(), 10);
        assert!(results.iter().all(|r| r.generated));

        pool.shutdown();
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn worker_pool_duplicate_prevention() {
        let temp_dir = std::env::temp_dir().join(format!("nce-pool-dup-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let mut pool = WorkerPool::new(
            temp_dir.clone(),
            42,
            WorkerPoolConfig {
                threads: 1,
                max_queue_size: 100,
                try_load_from_disk: false,
            },
        );

        let pos = ChunkPos { x: 0, z: 0 };
        let job = ChunkJob {
            pos,
            priority: Priority::Normal,
            try_load: false,
        };

        // First submission should succeed
        assert!(pool.submit(job.clone()));

        // Second submission of same chunk should fail (already in flight)
        assert!(!pool.submit(job));

        pool.shutdown();
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn worker_pool_priority_ordering() {
        let temp_dir = std::env::temp_dir().join(format!("nce-pool-prio-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let mut pool = WorkerPool::new(
            temp_dir.clone(),
            42,
            WorkerPoolConfig {
                threads: 1,
                max_queue_size: 100,
                try_load_from_disk: false,
            },
        );

        // Submit jobs with different priorities
        let positions = [
            (ChunkPos { x: 0, z: 0 }, Priority::Low),
            (ChunkPos { x: 1, z: 0 }, Priority::Critical),
            (ChunkPos { x: 2, z: 0 }, Priority::High),
            (ChunkPos { x: 3, z: 0 }, Priority::Normal),
        ];

        for (pos, priority) in positions {
            let job = ChunkJob {
                pos,
                priority,
                try_load: false,
            };
            pool.submit(job);
        }

        // Critical should be processed first
        let result = pool.result_rx.recv().unwrap();
        assert_eq!(result.pos.x, 1); // Critical priority

        pool.shutdown();
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
