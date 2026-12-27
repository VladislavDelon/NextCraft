//! Игровой цикл NextCraft Engine: winit ApplicationHandler,
//! стриминг чанков (worker → mesh → GPU), рендер, ввод, телеметрия.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use glam::{Mat4, Vec3};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use wgpu::util::DeviceExt;

use crate::block;
use crate::drops::Drops;
use crate::gpu::{DebugVertex, Gpu};
use crate::inventory::Inventory;
use crate::items::{item_of_block, ItemStack};
use crate::player::Player;
use crate::telemetry::Telemetry;
use crate::ui;
use crate::world::mesh;
use crate::world::greedy;
use crate::world::{ChunkPos, ChunkState, World, CHUNK_SIZE, WORLD_HEIGHT};
use crate::Cli;

/// Бюджет времени на построение мешей за кадр (мс) — защищает FPS
/// во время массовой загрузки.
const MESH_BUDGET_MS: f64 = 3.0;
/// Интервал автосохранения (сек).
const AUTOSAVE_SECS: f64 = 10.0;
/// Дистанция raycast для ломания/установки блоков.
const REACH: f64 = 6.0;
/// Кадр, на котором делается --screenshot.
const SCREENSHOT_FRAME: u64 = 150;

struct GpuChunk {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    indices: u32,
    /// Мировой AABB чанка для frustum culling.
    min: [f32; 3],
    max: [f32; 3],
}

pub struct App {
    cli: Cli,
    world: World,
    player: Player,
    telemetry: Telemetry,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    meshes: HashMap<ChunkPos, GpuChunk>,
    keys: HashSet<KeyCode>,
    pointer_locked: bool,
    pending_look: (f64, f64),
    last_frame: Instant,
    started: Instant,
    bench_frames: u64,
    screenshot_done: bool,
    last_autosave: Instant,
    /// Инвентарь игрока (36 слотов, 9 hotbar).
    inventory: Inventory,
    /// Выброшенные предметы в мире.
    drops: Drops,
    /// Открыто ли окно инвентаря (E).
    inv_open: bool,
    /// Последняя позиция курсора в px (для кликов по слотам).
    mouse_pos: (f32, f32),
    /// Блок под прицелом (для wireframe-подсветки).
    target_block: Option<(i32, i32, i32)>,
    draw_calls: u32,
}

pub fn run(cli: Cli, world: World) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut player = Player::spawn(&world);
    load_player_state(&world.root, &mut player);
    // Инвентарь: загружаем из мира; старые миры без inventory.json
    // получают креативный набор (все placeable-блоки).
    let mut inventory = crate::inventory::load_inventory(&world.root)
        .unwrap_or_else(|| {
            let mut inv = Inventory::default();
            inv.creative_fill();
            inv
        });
    inventory.select(0);
    let mut app = App {
        player,
        cli,
        world,
        telemetry: Telemetry::new(),
        window: None,
        gpu: None,
        meshes: HashMap::new(),
        keys: HashSet::new(),
        pointer_locked: false,
        pending_look: (0.0, 0.0),
        last_frame: Instant::now(),
        started: Instant::now(),
        bench_frames: 0,
        screenshot_done: false,
        last_autosave: Instant::now(),
        inventory,
        drops: Drops::default(),
        inv_open: false,
        mouse_pos: (0.0, 0.0),
        target_block: None,
        draw_calls: 0,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop: {e}"))
}

impl App {
    fn render_distance(&self) -> i32 {
        self.cli.render_distance
    }

    /// Один кадр: физика, стриминг, меши, телеметрия.
    fn frame(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f64();
        self.last_frame = now;
        self.bench_frames += 1;

        self.update_player(dt);
        self.update_drops(dt);
        self.update_streaming();
        self.process_mesh_queue();
        self.maybe_autosave();
        self.telemetry.frame(dt);

        if self.telemetry.should_report() {
            let total = self.world.chunks.len();
            self.telemetry.report(
                self.draw_calls,
                self.meshes.len(),
                total,
                self.world.worker_pool.stats().queue_size,
                self.world.mesh_queue.len(),
                self.world.in_flight.len(),
                self.player.pos,
                self.bench_remaining(),
            );
        }
    }

    fn bench_remaining(&self) -> Option<f64> {
        self.cli
            .bench_seconds
            .map(|s| (s - self.started.elapsed().as_secs_f64()).max(0.0))
    }

    fn update_player(&mut self, dt: f64) {
        // Накопленная дельта мыши → yaw/pitch.
        let (dx, dy) = self.pending_look;
        self.pending_look = (0.0, 0.0);
        self.player.yaw -= dx * 0.0026;
        self.player.pitch = (self.player.pitch - dy * 0.0026).clamp(
            -std::f64::consts::FRAC_PI_2 + 0.01,
            std::f64::consts::FRAC_PI_2 - 0.01,
        );

        let mut mx = 0.0;
        let mut mz = 0.0;
        if self.keys.contains(&KeyCode::KeyW) || self.keys.contains(&KeyCode::ArrowUp) {
            mz += 1.0;
        }
        if self.keys.contains(&KeyCode::KeyS) || self.keys.contains(&KeyCode::ArrowDown) {
            mz -= 1.0;
        }
        if self.keys.contains(&KeyCode::KeyA) || self.keys.contains(&KeyCode::ArrowLeft) {
            mx -= 1.0;
        }
        if self.keys.contains(&KeyCode::KeyD) || self.keys.contains(&KeyCode::ArrowRight) {
            mx += 1.0;
        }
        let jump = self.keys.contains(&KeyCode::Space);
        let sprint = self.keys.contains(&KeyCode::ShiftLeft)
            || self.keys.contains(&KeyCode::ShiftRight);

        if self.player.fly {
            // Полёт: Space вверх, Ctrl/C вниз; гравитация отключена в update().
            let up = if self.keys.contains(&KeyCode::Space) { 1.0 } else { 0.0 };
            let down = if self.keys.contains(&KeyCode::ControlLeft)
                || self.keys.contains(&KeyCode::KeyC)
            {
                1.0
            } else {
                0.0
            };
            self.player.vel.y = (up - down) * 12.0;
        }
        self.player
            .update(&self.world, dt, mx, mz, jump && !self.player.fly, sprint);
    }

    /// Физика дропов + подбор в инвентарь. Непоместившийся остаток
    /// возвращается в мир новым дропом у игрока.
    fn update_drops(&mut self, dt: f64) {
        let eye = self.player.eye_pos();
        let picked = self.drops.update(&self.world, self.player.pos, eye, dt);
        for stack in picked {
            let left = self.inventory.add(stack);
            if !left.is_empty() {
                let dir = self.player.look_dir();
                let pos = eye + dir * 1.5 + glam::DVec3::new(0.0, -0.3, 0.0);
                self.drops.spawn(pos, left);
            }
        }
    }

    fn update_streaming(&mut self) {
        let pchunk = ChunkPos::of_block(
            self.player.pos.x.floor() as i32,
            self.player.pos.z.floor() as i32,
        );
        self.world.update_streaming(pchunk, self.render_distance());

        // Submit chunk jobs to the worker pool with distance-based priority.
        self.world.submit_to_worker_pool(pchunk, self.render_distance());
        self.world.poll_worker_pool();

        // Выгрузка: wanted + кольцо 2 чанка запаса (граням нужно время
        // на перемешивание до исчезновения соседа).
        let mut keep = HashSet::with_capacity(self.world.wanted.len() * 4);
        for pos in &self.world.wanted {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    keep.insert(ChunkPos { x: pos.x + dx, z: pos.z + dz });
                }
            }
        }
        let removed = self.world.unload_outside(&keep);
        for pos in removed {
            self.meshes.remove(&pos);
        }
    }

    /// Строит и выгружает на GPU меши с бюджетом времени.
    fn process_mesh_queue(&mut self) {
        let budget = std::time::Duration::from_secs_f64(MESH_BUDGET_MS / 1000.0);
        let start = Instant::now();
        while start.elapsed() < budget {
            let Some(pos) = self.world.mesh_queue.pop_front() else {
                break;
            };
            let Some(chunk) = self.world.chunks.get(&pos) else {
                continue; // выгружен, пока ждал
            };
            if chunk.state == ChunkState::Ready {
                continue;
            }
            let mesh_data = {
                let w = &self.world;
                let c = w.chunks.get(&pos).expect("chunk checked above");
                if self.cli.naive_meshing {
                    mesh::build_mesh(pos.x, pos.z, &c.blocks, w)
                } else {
                    greedy::build_mesh_greedy(pos.x, pos.z, &c.blocks, w)
                }
            };
            if mesh_data.is_empty() {
                // Пустой чанк не получает GPU-буферов — только состояние.
                let first = self.world.mark_mesh_ready(pos);
                if first {
                    self.world.enqueue_neighbors(pos);
                }
                continue;
            }
            self.enqueue_gpu_chunk(pos, mesh_data);
            let first = self.world.mark_mesh_ready(pos);
            if first {
                self.world.enqueue_neighbors(pos);
            }
        }
    }

    fn enqueue_gpu_chunk(&mut self, pos: ChunkPos, data: mesh::MeshData) {
        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        let vb = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("chunk-vb"),
            contents: bytemuck::cast_slice(&data.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ib = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("chunk-ib"),
            contents: bytemuck::cast_slice(&data.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let indices = data.indices.len() as u32;
        let min = [
            pos.x as f32 * CHUNK_SIZE as f32,
            0.0,
            pos.z as f32 * CHUNK_SIZE as f32,
        ];
        let max = [
            min[0] + CHUNK_SIZE as f32,
            WORLD_HEIGHT as f32,
            min[2] + CHUNK_SIZE as f32,
        ];
        self.meshes.insert(pos, GpuChunk { vb, ib, indices, min, max });
    }

    fn maybe_autosave(&mut self) {
        if self.last_autosave.elapsed().as_secs_f64() >= AUTOSAVE_SECS {
            let saved = self.world.save_dirty();
            if saved > 0 {
                println!("[world] autosaved {saved} edited chunks");
            }
            save_player_state(&self.world.root, &self.player);
            let _ = crate::inventory::save_inventory(&self.world.root, &self.inventory);
            self.last_autosave = Instant::now();
        }
    }

    // ------------------------------------------------------------------
    // Рендер
    // ------------------------------------------------------------------

    fn render(&mut self) {
        let want_screenshot = self.cli.screenshot.is_some()
            && !self.screenshot_done
            && self.bench_frames >= SCREENSHOT_FRAME;
        let Some(gpu) = self.gpu.as_mut() else { return };
        let Some(window) = self.window.clone() else { return };
        let frame = match gpu.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost) | Err(wgpu::SurfaceError::Outdated) => {
                gpu.resize(window.inner_size().width, window.inner_size().height);
                return;
            }
            Err(wgpu::SurfaceError::Timeout) | Err(wgpu::SurfaceError::OutOfMemory) => return,
            Err(e) => {
                eprintln!("surface error: {e}");
                return;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Камера: perspective 70°, far покрывает render distance + запас.
        let eye = self.player.eye_pos();
        let dir = self.player.look_dir();
        let view_mat = Mat4::look_to_rh(
            Vec3::new(eye.x as f32, eye.y as f32, eye.z as f32),
            Vec3::new(dir.x as f32, dir.y as f32, dir.z as f32),
            Vec3::Y,
        );
        let aspect = gpu.config.width as f32 / gpu.config.height.max(1) as f32;
        let rd = self.cli.render_distance as f32;
        let far = rd * CHUNK_SIZE as f32 * 2.0 + 64.0;
        let proj = Mat4::perspective_rh(70.0_f32.to_radians(), aspect, 0.1, far);
        let view_proj = proj * view_mat;

        #[repr(C)]
        #[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
        struct Uniforms {
            view_proj: [[f32; 4]; 4],
            cam_pos: [f32; 4],
        }
        let uniforms = Uniforms {
            view_proj: view_proj.to_cols_array_2d(),
            cam_pos: [eye.x as f32, eye.y as f32, eye.z as f32, 0.0],
        };
        gpu.queue
            .write_buffer(&gpu.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        // Блок под прицелом — для wireframe-подсветки и взаимодействия.
        self.target_block = if self.inv_open {
            None
        } else {
            self.player
                .raycast(&self.world, REACH)
                .map(|(hit, _)| hit)
        };

        // UI-меш строим до заимствования encoder — данные CPU-side.
        let size = window.inner_size();
        let ui_mesh = ui::build_ui_mesh(
            &self.inventory,
            self.inv_open,
            self.mouse_pos,
            size.width as f32,
            size.height as f32,
        );

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let mut draws = 0u32;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.55,
                            g: 0.65,
                            b: 0.82,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, &gpu.bind_group, &[]);

            let planes = frustum_planes(&view_proj);
            for chunk in self.meshes.values() {
                if !aabb_in_frustum(&planes, chunk.min, chunk.max) {
                    continue;
                }
                let cx = (chunk.min[0] + chunk.max[0]) * 0.5;
                let cy = (chunk.min[1] + chunk.max[1]) * 0.5;
                let cz = (chunk.min[2] + chunk.max[2]) * 0.5;
                let dx = cx - eye.x as f32;
                let dy = cy - eye.y as f32;
                let dz = cz - eye.z as f32;
                if (dx * dx + dy * dy + dz * dz).sqrt() > far + 40.0 {
                    continue;
                }
                pass.set_vertex_buffer(0, chunk.vb.slice(..));
                pass.set_index_buffer(chunk.ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..chunk.indices, 0, 0..1);
                draws += 1;
            }

            // Wireframe-подсветка блока под прицелом.
            if let Some((bx, by, bz)) = self.target_block {
                let verts = debug_block_wire(bx, by, bz);
                gpu.queue.write_buffer(
                    &gpu.debug_vertex_buffer,
                    0,
                    bytemuck::cast_slice(&verts),
                );
                pass.set_pipeline(&gpu.debug_pipeline);
                pass.set_vertex_buffer(0, gpu.debug_vertex_buffer.slice(..));
                pass.draw(0..verts.len() as u32, 0..1);
            }
        }
        self.draw_calls = draws;

        // UI-проход: HUD/инвентарь поверх сцены, без depth-теста.
        if !ui_mesh.vertices.is_empty() {
            let n = ui_mesh.vertices.len().min(crate::gpu::UI_MAX_VERTS);
            let ni = ui_mesh.indices.len().min(crate::gpu::UI_MAX_INDICES);
            gpu.queue.write_buffer(
                &gpu.ui_vertex_buffer,
                0,
                bytemuck::cast_slice(&ui_mesh.vertices[..n]),
            );
            gpu.queue.write_buffer(
                &gpu.ui_index_buffer,
                0,
                bytemuck::cast_slice(&ui_mesh.indices[..ni]),
            );
            let mut ui_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            ui_pass.set_pipeline(&gpu.ui_pipeline);
            ui_pass.set_bind_group(0, &gpu.ui_bind_group, &[]);
            ui_pass.set_vertex_buffer(0, gpu.ui_vertex_buffer.slice(..));
            ui_pass.set_index_buffer(gpu.ui_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            ui_pass.draw_indexed(0..ni as u32, 0, 0..1);
        }

        // Скриншот: копируем кадр в staging buffer в том же submit.
        let mut staging = None;
        if want_screenshot {
            staging = Some(copy_frame_to_buffer(gpu, &frame.texture, &mut encoder));
        }
        gpu.queue.submit([encoder.finish()]);
        frame.present();

        if let Some((buffer, padded_row, w, h)) = staging {
            if let Some(path) = self.cli.screenshot.clone() {
                Self::save_screenshot(
                    &gpu.device,
                    &buffer,
                    padded_row,
                    w,
                    h,
                    gpu.config.format,
                    &path,
                );
                self.screenshot_done = true;
            }
        }
    }

    fn save_screenshot(
        device: &wgpu::Device,
        buffer: &wgpu::Buffer,
        padded_row: u32,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
        path: &std::path::Path,
    ) {
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::Maintain::Wait);
        match rx.recv_timeout(std::time::Duration::from_secs(2)) {
            Ok(Ok(())) => {}
            _ => {
                eprintln!("screenshot: buffer map failed");
                return;
            }
        }
        let data = slice.get_mapped_range();
        // Упаковка в PNG (RGBA8, top-down). Для BGRA-форматов меняем
        // местами R и B — в памяти кадра порядок B,G,R,A.
        let bgra = matches!(
            format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut img = Vec::with_capacity((w * h * 4) as usize);
        for row in 0..h {
            let start = (row * padded_row) as usize;
            let line = &data[start..start + (w * 4) as usize];
            if bgra {
                for px in line.chunks_exact(4) {
                    img.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
            } else {
                img.extend_from_slice(line);
            }
        }
        drop(data);
        buffer.unmap();
        let file = match std::fs::File::create(path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("screenshot: create {}: {e}", path.display());
                return;
            }
        };
        let writer = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        match encoder.write_header().and_then(|mut wr| wr.write_image_data(&img)) {
            Ok(_) => println!("screenshot saved: {}", path.display()),
            Err(e) => eprintln!("screenshot encode failed: {e}"),
        }
    }
}

/// Копирует текстуру кадра в читаемый буфер (до submit/present).
fn copy_frame_to_buffer(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    encoder: &mut wgpu::CommandEncoder,
) -> (wgpu::Buffer, u32, u32, u32) {
    let w = gpu.config.width;
    let h = gpu.config.height;
    let bytes_per_pixel = 4u32; // surface format Rgba8Unorm/Srgb typical
    let padded_row = (w * bytes_per_pixel).div_ceil(256) * 256;
    let size = padded_row * h;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("screenshot"),
        size: size as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    (buffer, padded_row, w, h)
}

// ---------------------------------------------------------------------
// Сохранение состояния игрока (player.json рядом с world.json)
// ---------------------------------------------------------------------

fn player_state_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join("player.json")
}

fn save_player_state(root: &std::path::Path, player: &Player) {
    let json = serde_json::json!({
        "pos": [player.pos.x, player.pos.y, player.pos.z],
        "yaw": player.yaw,
        "pitch": player.pitch,
        "fly": player.fly,
    });
    let _ = std::fs::write(player_state_path(root), serde_json::to_string(&json).unwrap());
}

fn load_player_state(root: &std::path::Path, player: &mut Player) {
    let Ok(text) = std::fs::read_to_string(player_state_path(root)) else {
        return;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let Some(pos) = v.get("pos").and_then(|p| p.as_array()) else {
        return;
    };
    if pos.len() == 3 {
        if let (Some(x), Some(y), Some(z)) = (
            pos[0].as_f64(),
            pos[1].as_f64(),
            pos[2].as_f64(),
        ) {
            // Не принимаем позиции внутри блоков/под картой — спавн безопаснее.
            if y > -10.0 && y < (WORLD_HEIGHT + 16) as f64 {
                player.pos = glam::DVec3::new(x, y, z);
                player.spawn_set = true;
            }
        }
    }
    if let Some(yaw) = v.get("yaw").and_then(|v| v.as_f64()) {
        player.yaw = yaw;
    }
    if let Some(pitch) = v.get("pitch").and_then(|v| v.as_f64()) {
        player.pitch = pitch.clamp(-1.5, 1.5);
    }
    if let Some(fly) = v.get("fly").and_then(|v| v.as_bool()) {
        player.fly = fly;
    }
    println!("[player] restored position from player.json");
}

fn digit_index(code: KeyCode) -> Option<usize> {
    Some(match code {
        KeyCode::Digit1 => 0,
        KeyCode::Digit2 => 1,
        KeyCode::Digit3 => 2,
        KeyCode::Digit4 => 3,
        KeyCode::Digit5 => 4,
        KeyCode::Digit6 => 5,
        KeyCode::Digit7 => 6,
        KeyCode::Digit8 => 7,
        KeyCode::Digit9 => 8,
        _ => return None,
    })
}

// ---------------------------------------------------------------------
// Frustum culling
// ---------------------------------------------------------------------

/// 6 плоскостей отсечения. Для wgpu depth [0,1]:
/// near = row2, far = row3 - row2.
fn frustum_planes(vp: &Mat4) -> [[f32; 4]; 6] {
    let m = vp.to_cols_array_2d();
    let r = |i: usize| [m[0][i], m[1][i], m[2][i], m[3][i]];
    let (r0, r1, r2, r3) = (r(0), r(1), r(2), r(3));
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    [
        add(r3, r0), // left:  clip.x + clip.w >= 0
        sub(r3, r0), // right: clip.w - clip.x >= 0
        add(r3, r1), // bottom
        sub(r3, r1), // top
        r2,          // near:  clip.z >= 0  (z-диапазон [0,1])
        sub(r3, r2), // far:   clip.w - clip.z >= 0
    ]
}

/// AABB vs frustum: p-vertex тест (true = хотя бы часть видима).
fn aabb_in_frustum(planes: &[[f32; 4]; 6], min: [f32; 3], max: [f32; 3]) -> bool {
    for p in planes {
        // Вершина AABB, наиболее удалённая «наружу» по нормали плоскости.
        let x = if p[0] >= 0.0 { max[0] } else { min[0] };
        let y = if p[1] >= 0.0 { max[1] } else { min[1] };
        let z = if p[2] >= 0.0 { max[2] } else { min[2] };
        if p[0] * x + p[1] * y + p[2] * z + p[3] < 0.0 {
            return false;
        }
    }
    true
}

/// 12 рёбер куба 1×1 в позиции блока (слегка расширен, z-fighting safe).
fn debug_block_wire(bx: i32, by: i32, bz: i32) -> Vec<DebugVertex> {
    const E: f32 = 0.002;
    let x0 = bx as f32 - E;
    let y0 = by as f32 - E;
    let z0 = bz as f32 - E;
    let x1 = bx as f32 + 1.0 + E;
    let y1 = by as f32 + 1.0 + E;
    let z1 = bz as f32 + 1.0 + E;
    let c = [0.05, 0.05, 0.08, 0.85];
    let v = |x: f32, y: f32, z: f32| DebugVertex { pos: [x, y, z], color: c };
    // Рёбра куба: 4 нижних, 4 верхних, 4 вертикальных.
    let edges = [
        // низ (y0)
        ([x0, y0, z0], [x1, y0, z0]), ([x1, y0, z0], [x1, y0, z1]),
        ([x1, y0, z1], [x0, y0, z1]), ([x0, y0, z1], [x0, y0, z0]),
        // верх (y1)
        ([x0, y1, z0], [x1, y1, z0]), ([x1, y1, z0], [x1, y1, z1]),
        ([x1, y1, z1], [x0, y1, z1]), ([x0, y1, z1], [x0, y1, z0]),
        // вертикали
        ([x0, y0, z0], [x0, y1, z0]), ([x1, y0, z0], [x1, y1, z0]),
        ([x1, y0, z1], [x1, y1, z1]), ([x0, y0, z1], [x0, y1, z1]),
    ];
    let mut out = Vec::with_capacity(24);
    for (a, b) in edges {
        out.push(v(a[0], a[1], a[2]));
        out.push(v(b[0], b[1], b[2]));
    }
    out
}

// ---------------------------------------------------------------------
// winit ApplicationHandler
// ---------------------------------------------------------------------

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("NextCraft Engine")
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create window"),
        );
        let gpu = pollster::block_on(Gpu::new(window.clone(), self.cli.backend.as_deref()));
        match gpu {
            Ok(g) => {
                println!("renderer ready: {}x{}", g.config.width, g.config.height);
                self.gpu = Some(g);
            }
            Err(err) => {
                eprintln!("FATAL: GPU init failed: {err}");
                event_loop.exit();
                return;
            }
        }
        self.window = Some(window);
        self.lock_pointer(true);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.world.save_all();
                save_player_state(&self.world.root, &self.player);
                let _ = crate::inventory::save_inventory(&self.world.root, &self.inventory);
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                if let PhysicalKey::Code(code) = key.physical_key {
                    match key.state {
                        ElementState::Pressed => {
                            self.keys.insert(code);
                            self.on_key_press(code);
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if state == ElementState::Pressed {
                    self.on_mouse_press(button);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_pos = (position.x as f32, position.y as f32);
                if self.pointer_locked {
                    if let Some(window) = &self.window {
                        let size = window.inner_size();
                        let cx = size.width as f64 / 2.0;
                        let cy = size.height as f64 / 2.0;
                        let dx = position.x - cx;
                        let dy = position.y - cy;
                        // Возврат курсора в центр; warp-событие даст ~0 дельты.
                        let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(
                            cx as i32, cy as i32,
                        ));
                        self.pending_look.0 += dx;
                        self.pending_look.1 += dy;
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let MouseScrollDelta::LineDelta(_, y) = delta {
                    let dir = if y > 0.0 { 1i32 } else { -1i32 };
                    self.inventory.cycle(dir);
                }
            }
            WindowEvent::RedrawRequested => {
                self.render();
                self.frame();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        if let Some(secs) = self.cli.bench_seconds {
            if self.started.elapsed().as_secs_f64() >= secs {
                println!(
                    "{}",
                    self.telemetry.bench_summary(
                        self.bench_frames,
                        self.started.elapsed().as_secs_f64()
                    )
                );
                self.world.save_all();
                save_player_state(&self.world.root, &self.player);
                let _ = crate::inventory::save_inventory(&self.world.root, &self.inventory);
                std::process::exit(0);
            }
        }
    }
}

impl App {
    fn on_key_press(&mut self, code: KeyCode) {
        match code {
            // E — открыть/закрыть инвентарь (курсор освобождается).
            KeyCode::KeyE => self.toggle_inventory(),
            // Escape: в инвентаре — закрыть; иначе отпустить курсор.
            KeyCode::Escape => {
                if self.inv_open {
                    self.set_inventory_open(false);
                } else {
                    self.lock_pointer(false);
                }
            }
            KeyCode::KeyF => {
                self.player.fly = !self.player.fly;
                self.player.vel.y = 0.0;
                println!("[player] fly={}", self.player.fly);
            }
            // Q — выбросить весь выбранный стак.
            KeyCode::KeyQ => {
                if !self.inv_open {
                    if let Some(stack) = self.inventory.drop_selected() {
                        let eye = self.player.eye_pos();
                        let pos = eye + self.player.look_dir() * 1.5
                            + glam::DVec3::new(0.0, -0.4, 0.0);
                        self.drops.spawn(pos, stack);
                    }
                }
            }
            KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4
            | KeyCode::Digit5 | KeyCode::Digit6 | KeyCode::Digit7 | KeyCode::Digit8
            | KeyCode::Digit9 => {
                if let Some(idx) = digit_index(code) {
                    self.inventory.select(idx);
                }
            }
            _ => {}
        }
    }

    fn toggle_inventory(&mut self) {
        self.set_inventory_open(!self.inv_open);
    }

    fn set_inventory_open(&mut self, open: bool) {
        self.inv_open = open;
        // Инвентарь требует свободного курсора; закрытие — обратно в lock.
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(if open {
                CursorGrabMode::None
            } else {
                CursorGrabMode::Locked
            });
            window.set_cursor_visible(open);
        }
        self.pointer_locked = !open;
    }

    fn on_mouse_press(&mut self, button: MouseButton) {
        if self.inv_open {
            self.on_inventory_click(button);
            return;
        }
        if !self.pointer_locked {
            self.lock_pointer(true);
            return;
        }
        match button {
            MouseButton::Left => self.break_block(),
            MouseButton::Right => self.place_block(),
            _ => {}
        }
    }

    /// Клик в окне инвентаря: слот → move/merge/split; вне панели →
    /// бросить предмет «с курсора» в мир.
    fn on_inventory_click(&mut self, button: MouseButton) {
        let right = button == MouseButton::Right;
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let hit = ui::slot_at(
            self.mouse_pos.0,
            self.mouse_pos.1,
            size.width as f32,
            size.height as f32,
        );
        if let Some(idx) = hit {
            self.inventory.click(idx, right);
        } else if let Some(stack) = self.inventory.drop_carried() {
            // Клик вне панели — выбросить carried-стак.
            let eye = self.player.eye_pos();
            let pos = eye + self.player.look_dir() * 2.0
                + glam::DVec3::new(0.0, -0.5, 0.0);
            self.drops.spawn(pos, stack);
        }
    }

    /// ЛКМ: разрушить блок под прицелом. Дроп — в инвентарь,
    /// при переполнении — в мир.
    fn break_block(&mut self) {
        let Some(((x, y, z), _)) = self.player.raycast(&self.world, REACH) else {
            return;
        };
        let id = self.world.get_block(x, y, z);
        if id == block::AIR || !block::BLOCKS[id as usize].breakable {
            return;
        }
        self.world.set_block(x, y, z, block::AIR);
        let stack = ItemStack::new(item_of_block(id), 1);
        let left = self.inventory.add(stack);
        if !left.is_empty() {
            let pos = glam::DVec3::new(x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5);
            self.drops.spawn(pos, left);
        }
    }

    /// ПКМ: установить блок из выбранного слота hotbar.
    fn place_block(&mut self) {
        let Some(b) = self.inventory.selected_block() else {
            return;
        };
        let Some((_, (px, py, pz))) = self.player.raycast(&self.world, REACH) else {
            return;
        };
        // Не ставим блок внутри игрока.
        let p = self.player.pos;
        let overlap = (px as f64) < p.x + 0.3
            && (px + 1) as f64 > p.x - 0.3
            && (py as f64) < p.y + 1.8
            && (py + 1) as f64 > p.y
            && (pz as f64) < p.z + 0.3
            && (pz + 1) as f64 > p.z - 0.3;
        if overlap || self.world.get_block(px, py, pz) != block::AIR {
            return;
        }
        if self.world.set_block(px, py, pz, b) {
            self.inventory.consume_selected(1);
        }
    }

    fn lock_pointer(&mut self, locked: bool) {
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(if locked {
                CursorGrabMode::Locked
            } else {
                CursorGrabMode::None
            });
            window.set_cursor_visible(!locked);
        }
        self.pointer_locked = locked;
    }
}
