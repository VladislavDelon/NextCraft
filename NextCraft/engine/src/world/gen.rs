//! Процедурная генерация чанков: детерминированный value-noise heightmap,
//! холмы, «пляжи», снег на вершинах, редкие деревья, простые пещеры.
//! Никаких ассетов Minecraft — всё считается из seed.

use crate::world::{CHUNK_AREA, CHUNK_SIZE, SEA_LEVEL, WORLD_HEIGHT};

/// Детерминированный хэш координат → [0,1). Основа всего шума и деревьев.
fn hash2(x: i32, y: i32, seed: u64) -> f32 {
    let mut h = seed ^ 0x9E37_79B9_7F4A_7C15;
    h = h.wrapping_add((x as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
    h = h.wrapping_add((y as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB));
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

fn hash3(x: i32, y: i32, z: i32, seed: u64) -> f32 {
    hash2(
        x ^ z.wrapping_mul(0x85EB_CA77u32 as i32),
        y ^ x.wrapping_mul(0xC2B2_AE3Du32 as i32),
        seed,
    )
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// 2D value noise в [0,1].
fn noise2(x: f32, y: f32, seed: u64) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = smooth(x - xi as f32);
    let yf = smooth(y - yi as f32);
    let a = hash2(xi, yi, seed);
    let b = hash2(xi + 1, yi, seed);
    let c = hash2(xi, yi + 1, seed);
    let d = hash2(xi + 1, yi + 1, seed);
    (a + (b - a) * xf) + ((c + (d - c) * xf) - (a + (b - a) * xf)) * yf
}

fn fbm2(x: f32, y: f32, octaves: u32, seed: u64) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += noise2(x * freq, y * freq, seed.wrapping_add(i as u64 * 0x1234_5678)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm
}

/// 3D value noise для пещер.
fn noise3(x: f32, y: f32, z: f32, seed: u64) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let zi = z.floor() as i32;
    let xf = smooth(x - xi as f32);
    let yf = smooth(y - yi as f32);
    let zf = smooth(z - zi as f32);
    let mut acc = 0.0;
    for dz in 0..=1 {
        for dy in 0..=1 {
            for dx in 0..=1 {
                let w = (if dx == 1 { xf } else { 1.0 - xf })
                    * (if dy == 1 { yf } else { 1.0 - yf })
                    * (if dz == 1 { zf } else { 1.0 - zf });
                acc += hash3(xi + dx, yi + dy, zi + dz, seed) * w;
            }
        }
    }
    acc
}

/// Высота поверхности в блоке (x,z) — только от мировых координат.
pub fn surface_height(wx: i32, wz: i32, seed: u64) -> i32 {
    let fx = wx as f32;
    let fz = wz as f32;
    // Континенты (низкочастотные) + холмы (средние) + детали.
    let continent = fbm2(fx * 0.006, fz * 0.006, 3, seed) * 22.0;
    let hills = fbm2(fx * 0.025 + 100.0, fz * 0.025 + 100.0, 4, seed.wrapping_add(7)) * 9.0;
    let detail = noise2(fx * 0.09 + 300.0, fz * 0.09 + 300.0, seed.wrapping_add(13)) * 3.0;
    (26.0 + continent + hills + detail).clamp(4.0, (WORLD_HEIGHT - 8) as f32) as i32
}

fn is_cave(x: i32, y: i32, z: i32, seed: u64) -> bool {
    // Тоннели: шум > порога, только ниже поверхности и выше дна.
    let n = noise3(x as f32 * 0.055, y as f32 * 0.085, z as f32 * 0.055, seed.wrapping_add(0xCAFE));
    n > 0.68
}

/// Детерминированное решение «дерево на этой колонне» — чтобы генерация
/// чанка не зависела от соседних (дерево может вылезти за границу чанка,
/// это допустимо: блоки за границей просто обрезаются по краю).
fn tree_at(wx: i32, wz: i32, surface_y: i32, seed: u64) -> Option<u8> {
    // Редкий лес на «травяных» высотах.
    let r = hash2(wx.div_euclid(2), wz.div_euclid(2), seed.wrapping_add(0x7EE5));
    if r < 0.012 && surface_y > SEA_LEVEL + 1 && surface_y < 44 {
        // Высота ствола 4..=6.
        let h = 4 + (hash2(wx, wz, seed.wrapping_add(1)) * 3.0) as u8;
        return Some(h);
    }
    None
}

/// Генерирует блоки одного чанка. `blocks` — срез длиной
/// CHUNK_SIZE*CHUNK_SIZE*WORLD_HEIGHT, индекс = x + z*16 + y*256.
pub fn generate_chunk(
    cx: i32,
    cz: i32,
    seed: u64,
    blocks: &mut [u8],
) {
    use crate::block::ids as b;
    debug_assert_eq!(blocks.len(), CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT);

    let base_x = cx * CHUNK_SIZE as i32;
    let base_z = cz * CHUNK_SIZE as i32;

    // 1) Высотная карта + камень/земля/покров.
    for lz in 0..CHUNK_SIZE {
        for lx in 0..CHUNK_SIZE {
            let wx = base_x + lx as i32;
            let wz = base_z + lz as i32;
            let h = surface_height(wx, wz, seed);
            for y in 0..WORLD_HEIGHT as i32 {
                let id = if y == 0 {
                    b::BEDROCK
                } else if y < h - 4 {
                    if is_cave(wx, y, wz, seed) {
                        b::AIR
                    } else {
                        b::STONE
                    }
                } else if y < h {
                    if is_cave(wx, y, wz, seed) {
                        b::AIR
                    } else {
                        b::DIRT
                    }
                } else if y == h {
                    if h <= SEA_LEVEL + 1 {
                        b::SAND
                    } else if h >= 46 {
                        b::SNOW
                    } else {
                        b::GRASS
                    }
                } else {
                    b::AIR
                };
                blocks[idx(lx, lz, y)] = id;
            }
        }
    }

    // 2) Деревья — второй проход, чтобы не зависеть от порядка колонн.
    for lz in 0..CHUNK_SIZE {
        for lx in 0..CHUNK_SIZE {
            let wx = base_x + lx as i32;
            let wz = base_z + lz as i32;
            let h = surface_height(wx, wz, seed);
            let Some(trunk_h) = tree_at(wx, wz, h, seed) else { continue };
            let surface = blocks[idx(lx, lz, h)];
            if surface != b::GRASS {
                continue;
            }
            let top = (h + trunk_h as i32).min(WORLD_HEIGHT as i32 - 1);
            for y in (h + 1)..=top {
                set_if_air(blocks, lx as i32, lz as i32, y, b::LOG);
            }
            // Крона: два яруса листьев.
            for dy in -2i32..=1 {
                let cy = top as i32 + dy;
                if cy <= h || cy >= WORLD_HEIGHT as i32 {
                    continue;
                }
                let r: i32 = if dy <= -1 { 2 } else { 1 };
                for dz in -r..=r {
                    for dx in -r..=r {
                        if dx == 0 && dz == 0 && dy < 0 {
                            continue; // ствол
                        }
                        if dx.abs() + dz.abs() + dy.abs() > 3 && r == 2 {
                            continue;
                        }
                        set_if_air(blocks, lx as i32 + dx, lz as i32 + dz, cy, b::LEAVES);
                    }
                }
            }
        }
    }
}

fn idx(x: usize, z: usize, y: i32) -> usize {
    debug_assert!(x < CHUNK_SIZE && z < CHUNK_SIZE);
    (x + z * CHUNK_SIZE) + (y.max(0) as usize) * CHUNK_AREA
}

fn set_if_air(blocks: &mut [u8], x: i32, z: i32, y: i32, id: u8) {
    if y < 0 || y >= WORLD_HEIGHT as i32 {
        return;
    }
    // Листья/бревно могут «вылезать» за край чанка — запись за границей
    // игнорируется (соседний чанк перезапишет при своей генерации,
    // что даёт лёгкое обрезание крон на границах — приемлемо для L8).
    if x < 0 || z < 0 || x >= CHUNK_SIZE as i32 || z >= CHUNK_SIZE as i32 {
        return;
    }
    let i = idx(x as usize, z as usize, y);
    if blocks[i] == crate::block::AIR {
        blocks[i] = id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic() {
        let mut a = vec![0u8; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        let mut b = vec![0u8; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        generate_chunk(3, -2, 42, &mut a);
        generate_chunk(3, -2, 42, &mut b);
        assert_eq!(a, b);
        let mut c = vec![0u8; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        generate_chunk(3, -2, 43, &mut c);
        assert_ne!(a, c);
    }

    #[test]
    fn surface_is_sane() {
        for x in -64..64 {
            for z in -64..64 {
                let h = surface_height(x, z, 7);
                assert!((4..(WORLD_HEIGHT as i32 - 8)).contains(&h), "h={h} at {x},{z}");
            }
        }
    }
}
