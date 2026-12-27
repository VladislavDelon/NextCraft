//! Naive per-face meshing с отсечением скрытых граней.
//! Каждая видимая грань = 4 вершины + 2 треугольника.
//! (Greedy meshing — отдельный следующий этап, см. AGENTS.md.)

use crate::block;
use crate::world::{CHUNK_AREA, CHUNK_SIZE, WORLD_HEIGHT};
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
    /// UV в мировых координатах вдоль плоскости грани — повторяется
    /// на каждый блок (см. atlas::face_uv).
    pub uv: [f32; 2],
    /// Слой текстурного атласа (atlas::layer_for).
    pub tile: f32,
}

#[derive(Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// 6 граней куба: нормаль + 4 вершины (counter-clockwise снаружи).
/// Вершины заданы так, что порядок индексов (0,1,2, 0,2,3) даёт лицевую
/// сторону при counter-clockwise winding (front = CCW в wgpu).
const FACES: [([[f32; 3]; 4], [f32; 3]); 6] = [
    // +X (east)
    ([[1.0, 0.0, 1.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 1.0]], [1.0, 0.0, 0.0]),
    // -X (west)
    ([[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [0.0, 1.0, 0.0]], [-1.0, 0.0, 0.0]),
    // +Y (top)
    ([[0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], [0.0, 1.0, 0.0]),
    // -Y (bottom)
    ([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0, 0.0, 1.0]], [0.0, -1.0, 0.0]),
    // +Z (south)
    ([[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]], [0.0, 0.0, 1.0]),
    // -Z (north)
    ([[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]], [0.0, 0.0, -1.0]),
];

/// Сосед чанка, который может понадобиться для кулинга граней.
/// `get` возвращает id блока или AIR для незагруженных областей.
pub trait NeighborAccess {
    fn block_at(&self, wx: i32, wy: i32, wz: i32) -> u8;
}

/// Строит меш чанка (cx,cz). Координаты вершин — мировые.
pub fn build_mesh(
    cx: i32,
    cz: i32,
    blocks: &[u8],
    neighbors: &dyn NeighborAccess,
) -> MeshData {
    let mut mesh = MeshData::default();
    let base_x = cx * CHUNK_SIZE as i32;
    let base_z = cz * CHUNK_SIZE as i32;

    for y in 0..WORLD_HEIGHT as i32 {
        for lz in 0..CHUNK_SIZE as i32 {
            for lx in 0..CHUNK_SIZE as i32 {
                let id = blocks[idx(lx as usize, lz as usize, y)];
                if id == block::AIR {
                    continue;
                }
                let wx = base_x + lx;
                let wz = base_z + lz;
                for (face_verts, normal) in FACES.iter() {
                    // Сосед по направлению нормали.
                    let (nx, ny, nz) = (wx + normal[0] as i32, y + normal[1] as i32, wz + normal[2] as i32);
                    let nid = if ny < 0 || ny >= WORLD_HEIGHT as i32 {
                        block::AIR
                    } else {
                        neighbors.block_at(nx, ny, nz)
                    };
                    // Грань скрыта сплошным соседом или «той же»
                    // прозрачной гранью (стекло/вода).
                    if block::face_hidden(id, nid) {
                        continue;
                    }
                    let base = mesh.vertices.len() as u32;
                    for v in face_verts.iter() {
                        let pos = [
                            wx as f32 + v[0],
                            y as f32 + v[1],
                            wz as f32 + v[2],
                        ];
                        mesh.vertices.push(Vertex {
                            pos,
                            normal: *normal,
                            // Белый цвет: альбедо берётся из атласа,
                            // vertex color остаётся для освещения/тинта.
                            color: [1.0, 1.0, 1.0, 1.0],
                            uv: crate::atlas::face_uv(pos, *normal),
                            tile: crate::atlas::layer_for(id, normal[1]) as f32,
                        });
                    }
                    mesh.indices.extend_from_slice(&[
                        base, base + 1, base + 2,
                        base, base + 2, base + 3,
                    ]);
                }
            }
        }
    }
    mesh
}

#[inline]
pub fn idx(x: usize, z: usize, y: i32) -> usize {
    x + z * CHUNK_SIZE + (y as usize) * CHUNK_AREA
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Full;
    impl NeighborAccess for Full {
        fn block_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            block::ids::STONE // всё вокруг — камень: граней быть не должно
        }
    }
    struct Air;
    impl NeighborAccess for Air {
        fn block_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            block::AIR
        }
    }

    #[test]
    fn single_block_in_air_emits_6_faces() {
        let mut blocks = vec![block::AIR; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        blocks[idx(5, 5, 10)] = block::ids::STONE;
        let mesh = build_mesh(0, 0, &blocks, &Air);
        assert_eq!(mesh.vertices.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
    }

    #[test]
    fn surrounded_block_emits_only_world_boundary_faces() {
        // Чанк целиком из камня: внутренние грани отсекаются, остаются
        // только верхняя и нижняя поверхности мира (соседи за пределами
        // WORLD_HEIGHT считаются воздухом).
        let mut blocks = vec![block::AIR; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        blocks.fill(block::ids::STONE);
        let mesh = build_mesh(0, 0, &blocks, &Full);
        // 16*16 верхних + 16*16 нижних граней = 512 квадов = 2048 вершин.
        assert_eq!(mesh.vertices.len(), 16 * 16 * 2 * 4);
        assert_eq!(mesh.indices.len(), 16 * 16 * 2 * 6);
    }
}
