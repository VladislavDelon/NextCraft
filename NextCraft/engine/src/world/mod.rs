//! Мир NextCraft: набор чанков 16×16×WORLD_HEIGHT, стриминг вокруг
//! игрока, сохранение/загрузка в собственном формате NCE1.

pub mod gen;
pub mod greedy;
pub mod mesh;
pub mod save;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use crate::block;

pub const CHUNK_SIZE: usize = 16;
pub const WORLD_HEIGHT: usize = 64;
pub const CHUNK_AREA: usize = CHUNK_SIZE * CHUNK_SIZE;
pub const SEA_LEVEL: i32 = 26;

/// Объём данных одного чанка: 16*16*64 = 16384 байта.
pub const CHUNK_BLOCKS: usize = CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub fn of_block(wx: i32, wz: i32) -> Self {
        Self { x: wx.div_euclid(CHUNK_SIZE as i32), z: wz.div_euclid(CHUNK_SIZE as i32) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChunkState {
    /// Блоки загружены, меш ещё не построен.
    PendingMesh,
    /// Меш построен и загружен на GPU.
    Ready,
    /// Блоки изменены — нужен пересчёт меша.
    Dirty,
}

pub struct Chunk {
    pub pos: ChunkPos,
    pub blocks: Box<[u8]>,
    pub state: ChunkState,
    /// Чанк менял игрок — сохранять при выгрузке/периодически.
    pub edited: bool,
    /// Меш уже строился хотя бы раз — при первой готовности помечаем
    /// соседей на ремеш (куллинг граней между чанками).
    pub meshed_once: bool,
}

/// Задание для worker-потока: загрузить с диска или сгенерировать.
/// Deprecated: use worker::ChunkJob instead.
#[deprecated(note = "Use worker::ChunkJob")]
pub enum Job {
    LoadOrGenerate(ChunkPos),
}

/// Результат worker-потока.
/// Deprecated: use worker::ChunkResult instead.
#[deprecated(note = "Use worker::ChunkResult")]
pub struct JobResult {
    pub pos: ChunkPos,
    pub blocks: Box<[u8]>,
    /// true — сгенерировано, false — прочитано с диска.
    pub generated: bool,
    /// Время обработки в worker'е, наносекунды.
    pub elapsed_ns: u128,
}

/// Single-threaded worker (legacy, kept for compatibility).
/// Deprecated: use worker::WorkerPool instead.
#[deprecated(note = "Use worker::WorkerPool")]
pub struct Worker {
    tx: mpsc::Sender<Job>,
    pub rx: mpsc::Receiver<JobResult>,
    /// Очередь ожидающих чанков (для статистики/ограничения).
    pub queued: usize,
}

#[allow(deprecated)]
impl Worker {
    pub fn spawn(world_dir: PathBuf, seed: u64) -> Self {
        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let (res_tx, res_rx) = mpsc::channel::<JobResult>();
        thread::Builder::new()
            .name("nextcraft-chunk-worker".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let Job::LoadOrGenerate(pos) = job;
                    let start = std::time::Instant::now();
                    // Сначала диск, потом генерация.
                    let (blocks, generated) = match save::load_chunk(&world_dir, pos.x, pos.z) {
                        Some(data) => (data.into_boxed_slice(), false),
                        None => {
                            let mut blocks = vec![0u8; CHUNK_BLOCKS];
                            gen::generate_chunk(pos.x, pos.z, seed, &mut blocks);
                            (blocks.into_boxed_slice(), true)
                        }
                    };
                    let elapsed_ns = start.elapsed().as_nanos();
                    if res_tx
                        .send(JobResult { pos, blocks, generated, elapsed_ns })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .expect("failed to spawn chunk worker");
        Self { tx: job_tx, rx: res_rx, queued: 0 }
    }

    pub fn request(&mut self, pos: ChunkPos) {
        self.queued += 1;
        // Канал неограничен — backpressure регулируется тем, что мы
        // шлём только недостающие чанки в радиусе.
        let _ = self.tx.send(Job::LoadOrGenerate(pos));
    }
}

pub struct World {
    /// Корень мира (worlds/<name>/) — там world.json и player.json.
    pub root: PathBuf,
    /// Каталог чанков NCE1 (root/chunks).
    pub dir: PathBuf,
    pub seed: u64,
    pub name: String,
    pub chunks: HashMap<ChunkPos, Chunk>,
    /// Чанки, ожидающие построения меша (state != Ready или dirty).
    pub mesh_queue: VecDeque<ChunkPos>,
    pub in_flight: HashSet<ChunkPos>,
    /// Чанки, помеченные на сохранение (edited).
    dirty_save: HashSet<ChunkPos>,
    /// Актуальное множество нужных чанков (обновляется каждый кадр).
    pub wanted: HashSet<ChunkPos>,
    #[allow(deprecated)]
    pub worker: Worker,
    /// New worker pool (optional, for multithreaded generation).
    pub worker_pool: Option<crate::worker::WorkerPool>,
    /// Счётчики для телеметрии.
    pub stats_generated: u64,
    pub stats_loaded_disk: u64,
    pub stats_unloaded: u64,
    pub stats_gen_ns_total: u128,
    pub stats_mesh_count: u64,
}

impl World {
    /// Открывает мир: читает world.json (seed), поднимает worker.
    pub fn open(dir: &PathBuf, name: String) -> Result<Self, String> {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("create {}: {e}", dir.display()))?;
        let manifest = dir.join("world.json");
        let seed = if manifest.exists() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|e| format!("read {}: {e}", manifest.display()))?;
            let v: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| format!("parse {}: {e}", manifest.display()))?;
            v.get("seed")
                .and_then(|s| s.as_u64())
                .unwrap_or_else(|| name_seed(&name))
        } else {
            let seed = name_seed(&name);
            let json = serde_json::json!({
                "name": name,
                "seed": seed,
                "version": 1,
                "created_at": chrono_now(),
            });
            std::fs::write(&manifest, serde_json::to_string_pretty(&json).unwrap())
                .map_err(|e| format!("write {}: {e}", manifest.display()))?;
            seed
        };
        let chunks_dir = dir.join("chunks");
        std::fs::create_dir_all(&chunks_dir)
            .map_err(|e| format!("create {}: {e}", chunks_dir.display()))?;
        let worker_dir = chunks_dir.clone();

        // Initialize worker pool for multithreaded chunk generation
        let worker_pool = crate::worker::WorkerPool::new(
            worker_dir.clone(),
            seed,
            crate::worker::WorkerPoolConfig::default(),
        );

        #[allow(deprecated)]
        Ok(Self {
            root: dir.clone(),
            dir: chunks_dir,
            seed,
            name,
            chunks: HashMap::new(),
            mesh_queue: VecDeque::new(),
            in_flight: HashSet::new(),
            dirty_save: HashSet::new(),
            wanted: HashSet::new(),
            worker: Worker::spawn(worker_dir, seed),
            worker_pool: Some(worker_pool),
            stats_generated: 0,
            stats_loaded_disk: 0,
            stats_unloaded: 0,
            stats_gen_ns_total: 0,
            stats_mesh_count: 0,
        })
    }

    /// Координаты чанка → блоки (с учётом кэша).
    #[inline]
    pub fn get_block(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        if wy < 0 || wy >= WORLD_HEIGHT as i32 {
            return block::AIR;
        }
        let pos = ChunkPos::of_block(wx, wz);
        let Some(chunk) = self.chunks.get(&pos) else {
            return block::AIR; // незагруженный чанк = воздух для кулинга
        };
        let lx = wx.rem_euclid(CHUNK_SIZE as i32) as usize;
        let lz = wz.rem_euclid(CHUNK_SIZE as i32) as usize;
        chunk.blocks[lx + lz * CHUNK_SIZE + wy as usize * CHUNK_AREA]
    }

    /// Жёсткая ли колонка для коллизий/рудара.
    #[inline]
    pub fn is_solid_at(&self, wx: i32, wy: i32, wz: i32) -> bool {
        block::is_solid(self.get_block(wx, wy, wz))
    }

    /// Устанавливает блок (редактирование игроком). Помечает чанки dirty.
    /// Возвращает false, если чанк не загружен.
    pub fn set_block(&mut self, wx: i32, wy: i32, wz: i32, id: u8) -> bool {
        if wy < 0 || wy >= WORLD_HEIGHT as i32 {
            return false;
        }
        let pos = ChunkPos::of_block(wx, wz);
        let Some(chunk) = self.chunks.get_mut(&pos) else {
            return false;
        };
        let lx = wx.rem_euclid(CHUNK_SIZE as i32) as usize;
        let lz = wz.rem_euclid(CHUNK_SIZE as i32) as usize;
        let i = lx + lz * CHUNK_SIZE + wy as usize * CHUNK_AREA;
        if chunk.blocks[i] == id {
            return true;
        }
        chunk.blocks[i] = id;
        chunk.edited = true;
        chunk.state = ChunkState::Dirty;
        self.dirty_save.insert(pos);
        self.enqueue_mesh(pos);
        // Если правка на границе чанка — сосед тоже надо перемешать.
        let bx = lx == 0 || lx == CHUNK_SIZE - 1;
        let bz = lz == 0 || lz == CHUNK_SIZE - 1;
        if bx {
            let n = ChunkPos { x: pos.x + if lx == 0 { -1 } else { 1 }, z: pos.z };
            self.mark_neighbor_dirty(n);
        }
        if bz {
            let n = ChunkPos { x: pos.x, z: pos.z + if lz == 0 { -1 } else { 1 } };
            self.mark_neighbor_dirty(n);
        }
        true
    }

    fn mark_neighbor_dirty(&mut self, pos: ChunkPos) {
        if let Some(c) = self.chunks.get_mut(&pos) {
            c.state = ChunkState::Dirty;
            self.enqueue_mesh(pos);
        }
    }

    /// Помечает чанк на перестроение меша (без дублей в очереди).
    pub fn enqueue_mesh(&mut self, pos: ChunkPos) {
        if !self.mesh_queue.contains(&pos) {
            self.mesh_queue.push_back(pos);
        }
    }

    /// Принимает результаты worker'а. Чанки вне актуального `wanted`
    /// (игрок ушёл, пока шла генерация) отбрасываются.
    pub fn poll_worker(&mut self) -> Vec<ChunkPos> {
        let mut arrived = Vec::new();
        while let Ok(res) = self.worker.rx.try_recv() {
            self.in_flight.remove(&res.pos);
            self.worker.queued = self.worker.queued.saturating_sub(1);
            self.stats_gen_ns_total += res.elapsed_ns;
            if res.generated {
                self.stats_generated += 1;
            } else {
                self.stats_loaded_disk += 1;
            }
            if !self.wanted.contains(&res.pos) && !self.chunks.contains_key(&res.pos) {
                continue; // устаревший результат
            }
            match self.chunks.entry(res.pos) {
                std::collections::hash_map::Entry::Occupied(mut e) => {
                    // Чанк уже в мире (например, соседний remesh) —
                    // не перезаписываем пользовательские правки.
                    if !e.get().edited {
                        e.get_mut().blocks = res.blocks;
                        e.get_mut().state = ChunkState::PendingMesh;
                    }
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(Chunk {
                        pos: res.pos,
                        blocks: res.blocks,
                        state: ChunkState::PendingMesh,
                        edited: false,
                        meshed_once: false,
                    });
                }
            }
            self.enqueue_mesh(res.pos);
            arrived.push(res.pos);
        }
        arrived
    }

    /// Отмечает чанк как отрисованный на GPU. Возвращает true при первой
    /// готовности — тогда app должен поставить соседей в очередь на ремеш
    /// (грань между чанками кулилась как «воздух» до загрузки соседа).
    pub fn mark_mesh_ready(&mut self, pos: ChunkPos) -> bool {
        let mut first = false;
        if let Some(c) = self.chunks.get_mut(&pos) {
            c.state = ChunkState::Ready;
            if !c.meshed_once {
                c.meshed_once = true;
                first = true;
            }
        }
        self.stats_mesh_count += 1;
        first
    }

    /// Ставит 4 горизонтальных соседа в очередь на ремеш.
    pub fn enqueue_neighbors(&mut self, pos: ChunkPos) {
        for n in [
            ChunkPos { x: pos.x - 1, z: pos.z },
            ChunkPos { x: pos.x + 1, z: pos.z },
            ChunkPos { x: pos.x, z: pos.z - 1 },
            ChunkPos { x: pos.x, z: pos.z + 1 },
        ] {
            if self.chunks.contains_key(&n) {
                self.enqueue_mesh(n);
            }
        }
    }

    /// Синхронно генерирует и вставляет чанк (спавн, тесты) — чтобы
    /// игрок не появился внутри ещё не сгенерированной земли.
    pub fn insert_generated(&mut self, pos: ChunkPos) {
        if self.chunks.contains_key(&pos) {
            return;
        }
        let mut blocks = vec![0u8; CHUNK_BLOCKS];
        gen::generate_chunk(pos.x, pos.z, self.seed, &mut blocks);
        self.chunks.insert(
            pos,
            Chunk {
                pos,
                blocks: blocks.into_boxed_slice(),
                state: ChunkState::PendingMesh,
                edited: false,
                meshed_once: false,
            },
        );
        self.enqueue_mesh(pos);
    }

    /// Обновляет wanted-множество и возвращает чанки, которые надо
    /// запросить у worker'а (в радиусе, ещё не в мире, не в полёте).
    pub fn update_streaming(&mut self, center: ChunkPos, radius: i32) -> Vec<ChunkPos> {
        self.wanted = self.wanted_chunks(center, radius);
        let mut to_request = Vec::new();
        for &pos in &self.wanted {
            if !self.chunks.contains_key(&pos) && !self.in_flight.contains(&pos) {
                to_request.push(pos);
            }
        }
        to_request
    }

    /// Submit chunk jobs to the worker pool with priority based on distance.
    /// Returns the number of jobs successfully submitted.
    pub fn submit_to_worker_pool(&mut self, center: ChunkPos, radius: i32) -> usize {
        let mut submitted = 0;
        let mut jobs = Vec::new();

        // Collect all wanted chunks that aren't loaded or in flight
        for &pos in &self.wanted {
            if !self.chunks.contains_key(&pos) && !self.in_flight.contains(&pos) {
                // Calculate priority based on distance from center
                let dx = pos.x - center.x;
                let dz = pos.z - center.z;
                let dist = (dx * dx + dz * dz) as i32;

                let priority = if dist <= 4 {
                    crate::worker::Priority::Critical
                } else if dist <= 16 {
                    crate::worker::Priority::High
                } else if dist <= 64 {
                    crate::worker::Priority::Normal
                } else {
                    crate::worker::Priority::Low
                };

                jobs.push(crate::worker::ChunkJob {
                    pos,
                    priority,
                    try_load: true,
                });
            }
        }

        // Submit jobs to worker pool
        if let Some(ref mut pool) = self.worker_pool {
            for job in jobs {
                let pos = job.pos;
                if pool.submit(job) {
                    self.in_flight.insert(pos);
                    submitted += 1;
                }
            }
        }

        submitted
    }

    /// Poll worker pool for completed results.
    /// Returns the number of results processed.
    pub fn poll_worker_pool(&mut self) -> usize {
        let mut processed = 0;
        let mut results = Vec::new();

        // Collect all available results first to avoid borrow issues
        if let Some(ref mut pool) = self.worker_pool {
            while let Ok(result) = pool.result_rx.try_recv() {
                pool.complete(result.pos);
                results.push(result);
            }
        }

        // Process results
        for result in results {
            self.in_flight.remove(&result.pos);
            self.stats_gen_ns_total += result.elapsed_ns;

            if result.generated {
                self.stats_generated += 1;
            } else {
                self.stats_loaded_disk += 1;
            }

            // Only process if still wanted
            if !self.wanted.contains(&result.pos) && !self.chunks.contains_key(&result.pos) {
                continue;
            }

            match self.chunks.entry(result.pos) {
                std::collections::hash_map::Entry::Occupied(mut e) => {
                    if !e.get().edited {
                        e.get_mut().blocks = result.blocks;
                        e.get_mut().state = ChunkState::PendingMesh;
                    }
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(Chunk {
                        pos: result.pos,
                        blocks: result.blocks,
                        state: ChunkState::PendingMesh,
                        edited: false,
                        meshed_once: false,
                    });
                }
            }

            self.enqueue_mesh(result.pos);
            processed += 1;
        }

        processed
    }

    /// Чанки за пределами радиуса выгружаются. `keep` — множество нужных.
    /// Грязные чанки сохраняются перед выгрузкой.
    pub fn unload_outside(&mut self, keep: &HashSet<ChunkPos>) -> Vec<ChunkPos> {
        let mut removed = Vec::new();
        let keys: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        for pos in keys {
            if !keep.contains(&pos) {
                if let Some(chunk) = self.chunks.remove(&pos) {
                    if chunk.edited || self.dirty_save.contains(&pos) {
                        let _ = save::save_chunk(&self.dir, pos.x, pos.z, &chunk.blocks, true);
                    }
                    self.dirty_save.remove(&pos);
                    self.in_flight.remove(&pos);
                    self.mesh_queue.retain(|p| *p != pos);
                    self.stats_unloaded += 1;
                    removed.push(pos);
                }
            }
        }
        removed
    }

    /// Периодическое сохранение всех отредактированных чанков.
    pub fn save_dirty(&mut self) -> usize {
        let dirty: Vec<ChunkPos> = self.dirty_save.iter().copied().collect();
        let mut saved = 0;
        for pos in dirty {
            if let Some(chunk) = self.chunks.get(&pos) {
                if save::save_chunk(&self.dir, pos.x, pos.z, &chunk.blocks, true).is_ok() {
                    saved += 1;
                }
            }
            self.dirty_save.remove(&pos);
        }
        saved
    }

    /// Сохранить ВСЁ при выходе.
    pub fn save_all(&mut self) {
        let positions: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        for pos in positions {
            if let Some(chunk) = self.chunks.get(&pos) {
                if chunk.edited {
                    let _ = save::save_chunk(&self.dir, pos.x, pos.z, &chunk.blocks, true);
                }
            }
        }
        self.dirty_save.clear();
    }

    pub fn wanted_chunks(&self, center: ChunkPos, radius: i32) -> HashSet<ChunkPos> {
        let mut set = HashSet::with_capacity(((2 * radius + 1) * (2 * radius + 1)) as usize);
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                set.insert(ChunkPos { x: center.x + dx, z: center.z + dz });
            }
        }
        set
    }
}

fn name_seed(name: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in name.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn chrono_now() -> String {
    // Без chrono-зависимости: UNIX-время достаточно для манифеста.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

impl mesh::NeighborAccess for World {
    fn block_at(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        self.get_block(wx, wy, wz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_pos_math() {
        assert_eq!(ChunkPos::of_block(0, 0), ChunkPos { x: 0, z: 0 });
        assert_eq!(ChunkPos::of_block(15, 15), ChunkPos { x: 0, z: 0 });
        assert_eq!(ChunkPos::of_block(16, 0), ChunkPos { x: 1, z: 0 });
        assert_eq!(ChunkPos::of_block(-1, -1), ChunkPos { x: -1, z: -1 });
    }

    #[test]
    fn name_seed_stable() {
        assert_eq!(name_seed("world"), name_seed("world"));
        assert_ne!(name_seed("a"), name_seed("b"));
    }
}
