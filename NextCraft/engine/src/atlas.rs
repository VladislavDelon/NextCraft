//! Texture atlas for the voxel engine.
//!
//! Implemented as a `texture_2d_array`: each array layer is one 16×16
//! tile. Layer index = `block_id * 3 + face_kind` (top/side/bottom).
//!
//! Why an array instead of a classic 2D atlas: greedy-merged quads span
//! several blocks and need the tile to *repeat* per block. With an array
//! layer the whole layer is the repeating unit, so vertex UVs are simply
//! world coordinates along the face plane with `Repeat` addressing —
//! correct tiling, zero bleeding, per-layer mipmaps.
//!
//! All textures are generated procedurally from the block palette in
//! `block.rs` — no external assets.

use crate::block;

/// Tile resolution (square).
pub const TILE: u32 = 16;
/// Mip levels for a 16px tile: 16,8,4,2,1.
pub const MIP_LEVELS: u32 = 5;
/// Array layers: block ids 1..=13 × 3 face kinds = 39, rounded to 48.
pub const LAYERS: u32 = 48;

/// Face kind within a block's 3-layer group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FaceKind {
    Top = 0,
    Side = 1,
    Bottom = 2,
}

/// Layer index for a block face. `ny` is the face normal's Y component.
#[inline]
pub fn layer_for(id: u8, ny: f32) -> u32 {
    let kind = if ny > 0.5 {
        FaceKind::Top
    } else if ny < -0.5 {
        FaceKind::Bottom
    } else {
        FaceKind::Side
    };
    id as u32 * 3 + kind as u32
}

/// UV coordinates for a vertex, in *world units* along the face plane.
/// The sampler wraps, so integer steps repeat the tile once per block.
/// `pos` is the vertex world position; `normal` selects the plane axes.
#[inline]
pub fn face_uv(pos: [f32; 3], normal: [f32; 3]) -> [f32; 2] {
    let an = [normal[0].abs(), normal[1].abs(), normal[2].abs()];
    if an[1] > 0.5 {
        // Horizontal faces: u = x, v = z (top) or v = -z (bottom, mirrored
        // so the texture isn't upside down when viewed from below).
        if normal[1] > 0.0 {
            [pos[0], pos[2]]
        } else {
            [pos[0], -pos[2]]
        }
    } else if an[0] > 0.5 {
        // ±X faces: u = ±z, v = -y.
        [normal[0] * pos[2], -pos[1]]
    } else {
        // ±Z faces: u = ±x, v = -y.
        [normal[0] * pos[0], -pos[1]]
    }
}

// ---------------------------------------------------------------------
// Procedural texture generation
// ---------------------------------------------------------------------

/// Deterministic per-pixel hash → [0,1).
#[inline]
fn hash2(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6b343)
        ^ y.wrapping_mul(0xd8163841)
        ^ seed.wrapping_mul(0xcb1ab31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a2d39);
    h ^= h >> 15;
    ((h & 0xffffff) as f32) / 16777216.0
}

/// Base color of a (block, face-kind) tile from the block palette.
fn base_color(id: u8, kind: FaceKind) -> [f32; 3] {
    let def = &block::BLOCKS[id as usize];
    match kind {
        FaceKind::Top => def.top,
        FaceKind::Bottom => def.bottom,
        FaceKind::Side => def.side,
    }
}

/// Generate the 16×16 RGBA pixels for one tile.
pub(crate) fn tile_pixels(id: u8, kind: FaceKind) -> [u8; (TILE * TILE * 4) as usize] {
    let mut px = [0u8; (TILE * TILE * 4) as usize];
    let base = base_color(id, kind);
    let seed = id as u32 * 7 + kind as u32;

    for y in 0..TILE {
        for x in 0..TILE {
            let i = ((y * TILE + x) * 4) as usize;
            let (r, g, b) = shade_pixel(id, kind, x, y, base, seed);
            px[i] = r;
            px[i + 1] = g;
            px[i + 2] = b;
            px[i + 3] = tile_alpha(id);
        }
    }
    px
}

/// Alpha канала тайла: прозрачные блоки получают полупрозрачность,
/// остальные — 255. Смешивание включено в render pipeline.
fn tile_alpha(id: u8) -> u8 {
    match id {
        block::ids::GLASS => 72,
        block::ids::WATER => 150,
        _ => 255,
    }
}

/// Per-pixel shading: palette color + deterministic noise + patterns.
fn shade_pixel(
    id: u8,
    kind: FaceKind,
    x: u32,
    y: u32,
    base: [f32; 3],
    seed: u32,
) -> (u8, u8, u8) {
    // Texture-space y: row 0 = top of tile. World-up maps to smaller v,
    // i.e. top rows of the tile are the "top" of the block face.
    let n = hash2(x, y, seed);
    let n2 = hash2(x ^ 0x9e37, y ^ 0x9e37, seed);

    let mut col = base;
    match id {
        block::ids::GRASS if kind == FaceKind::Side => {
            // Dirt body with a ragged green strip on top (~4 rows).
            let green_h = 4 + (n * 3.0) as u32;
            if y < green_h {
                col = block::BLOCKS[block::ids::GRASS as usize].top;
            } else {
                col = block::BLOCKS[block::ids::DIRT as usize].side;
            }
            let j = (n2 - 0.5) * 0.08;
            col = [col[0] + j, col[1] + j, col[2] + j];
        }
        block::ids::LOG if kind == FaceKind::Side => {
            // Vertical bark stripes.
            let stripe = if x % 4 == 0 { -0.10 } else { 0.04 };
            let j = (n2 - 0.5) * 0.06 + stripe;
            col = [col[0] + j, col[1] + j * 0.8, col[2] + j * 0.6];
        }
        block::ids::PLANKS => {
            // Horizontal plank seams every 4 rows + per-plank tint.
            let seam = if y % 4 == 3 { -0.16 } else { 0.0 };
            let plank = ((y / 4) % 2) as f32 * 0.03;
            let j = (n2 - 0.5) * 0.05 + seam + plank;
            col = [col[0] + j, col[1] + j, col[2] + j];
        }
        block::ids::LEAVES => {
            // Darker blotches.
            let j = (n - 0.5) * 0.22 + if n2 > 0.8 { -0.12 } else { 0.0 };
            col = [col[0] + j, col[1] + j, col[2] + j];
        }
        block::ids::BEDROCK => {
            // High-contrast mottling.
            let j = (n - 0.5) * 0.5;
            col = [col[0] + j, col[1] + j, col[2] + j];
        }
        block::ids::COBBLESTONE => {
            // Каменные «ячейки»: сетка 4px + шум внутри ячеек.
            let cell = (x / 4 + y / 4) % 2;
            let edge = x % 4 == 0 || y % 4 == 0;
            let j = (n - 0.5) * 0.10 + if edge { -0.10 } else { cell as f32 * 0.05 };
            col = [col[0] + j, col[1] + j, col[2] + j];
        }
        block::ids::GRAVEL => {
            // Многоцветная галька: крупные пятна 3-4 цветов.
            let pick = (hash2(x / 3, y / 3, seed) * 3.0) as u32;
            let tone = match pick {
                0 => [0.45, 0.42, 0.38],
                1 => [0.60, 0.56, 0.50],
                _ => [0.38, 0.36, 0.34],
            };
            col = [
                tone[0] + (n2 - 0.5) * 0.08,
                tone[1] + (n2 - 0.5) * 0.08,
                tone[2] + (n2 - 0.5) * 0.08,
            ];
        }
        block::ids::GLASS => {
            // Почти прозрачное стекло: лёгкий голубой оттенок + блик.
            let j = (n - 0.5) * 0.04;
            col = [col[0] + j, col[1] + j, col[2] + j];
        }
        block::ids::WATER => {
            // Вода: волнистые полосы + шум.
            let wave = ((x + y / 2) % 8) as f32 / 8.0 * 0.08;
            let j = (n - 0.5) * 0.06 + wave;
            col = [col[0] + j, col[1] + j * 1.2, col[2] + j];
        }
        _ => {
            // Generic fine noise for stone/dirt/sand/snow.
            let amp = if id == block::ids::SNOW { 0.03 } else { 0.07 };
            let j = (n - 0.5) * amp + (n2 - 0.5) * amp * 0.5;
            col = [col[0] + j, col[1] + j, col[2] + j];
        }
    }

    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    (to(col[0]), to(col[1]), to(col[2]))
}

// ---------------------------------------------------------------------
// Mipmaps (CPU box filter — one-time cost at startup)
// ---------------------------------------------------------------------

/// Downsample one RGBA level by 2× (box filter). Returns None at 1×1.
fn downsample(src: &[u8], w: u32, h: u32) -> Option<(Vec<u8>, u32, u32)> {
    if w <= 1 && h <= 1 {
        return None;
    }
    let nw = w.div_ceil(2);
    let nh = h.div_ceil(2);
    let mut dst = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = [0u32; 4];
            let mut cnt = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = x * 2 + dx;
                    let sy = y * 2 + dy;
                    if sx < w && sy < h {
                        let i = ((sy * w + sx) * 4) as usize;
                        for c in 0..4 {
                            acc[c] += src[i + c] as u32;
                        }
                        cnt += 1;
                    }
                }
            }
            let di = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                dst[di + c] = (acc[c] / cnt) as u8;
            }
        }
    }
    Some((dst, nw, nh))
}

/// All mip levels for one tile, level 0 first.
fn tile_mips(id: u8, kind: FaceKind) -> Vec<Vec<u8>> {
    let mut levels = vec![tile_pixels(id, kind).to_vec()];
    let (mut w, mut h) = (TILE, TILE);
    while let Some((next, nw, nh)) = downsample(levels.last().unwrap(), w, h) {
        levels.push(next);
        w = nw;
        h = nh;
    }
    levels
}

// ---------------------------------------------------------------------
// GPU upload
// ---------------------------------------------------------------------

/// Build the atlas texture (all layers + mipmaps) and its sampler.
pub fn create_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::Sampler) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("block-atlas"),
        size: wgpu::Extent3d {
            width: TILE,
            height: TILE,
            depth_or_array_layers: LAYERS,
        },
        mip_level_count: MIP_LEVELS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    // Layer l encodes block id = l/3, kind = l%3. Skip unused layers
    // with a magenta debug color so mistakes are visible.
    for layer in 0..LAYERS {
        let id = (layer / 3) as u8;
        let kind = match layer % 3 {
            0 => FaceKind::Top,
            1 => FaceKind::Side,
            _ => FaceKind::Bottom,
        };
        let mips = if id == block::AIR || id as usize >= block::ids::COUNT {
            // Debug magenta for unassigned layers.
            let mut px = vec![0u8; (TILE * TILE * 4) as usize];
            for i in 0..(TILE * TILE) as usize {
                px[i * 4] = 255;
                px[i * 4 + 1] = 0;
                px[i * 4 + 2] = 255;
                px[i * 4 + 3] = 255;
            }
            let mut levels = vec![px];
            let (mut w, mut h) = (TILE, TILE);
            while let Some((next, nw, nh)) = downsample(levels.last().unwrap(), w, h) {
                levels.push(next);
                w = nw;
                h = nh;
            }
            levels
        } else {
            tile_mips(id, kind)
        };

        for (level, data) in mips.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some((TILE >> level) * 4),
                    rows_per_image: Some(TILE >> level),
                },
                wgpu::Extent3d {
                    width: TILE >> level,
                    height: TILE >> level,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("block-atlas-sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    (texture, sampler)
}
