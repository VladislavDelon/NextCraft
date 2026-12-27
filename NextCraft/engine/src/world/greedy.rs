//! Greedy meshing algorithm for voxel chunks.
//!
//! Combines adjacent faces with the same material into larger quads,
//! reducing vertex count and draw calls significantly.

use crate::block;
use crate::world::mesh::{MeshData, NeighborAccess, Vertex};
use crate::world::{CHUNK_AREA, CHUNK_SIZE, WORLD_HEIGHT};

/// Direction of a face for greedy meshing.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum FaceDir {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

/// A quad in the greedy mesh (4 vertices).
#[derive(Clone, Debug)]
struct Quad {
    /// Corner positions (world coordinates)
    corners: [[f32; 3]; 4],
    /// Normal vector
    normal: [f32; 3],
    /// Color for all vertices
    color: [f32; 3],
    /// UV coordinates for texture mapping (future use)
    uvs: [[f32; 2]; 4],
}

/// Build mesh using greedy meshing algorithm.
/// This is significantly faster than naive per-face meshing for large
/// areas of the same material.
pub fn build_mesh_greedy(
    cx: i32,
    cz: i32,
    blocks: &[u8],
    neighbors: &dyn NeighborAccess,
) -> MeshData {
    let mut quads = Vec::new();
    let base_x = cx * CHUNK_SIZE as i32;
    let base_z = cz * CHUNK_SIZE as i32;

    // Process each face direction separately
    for dir in [
        FaceDir::PositiveX,
        FaceDir::NegativeX,
        FaceDir::PositiveY,
        FaceDir::NegativeY,
        FaceDir::PositiveZ,
        FaceDir::NegativeZ,
    ] {
        build_faces_for_direction(dir, cx, cz, base_x, base_z, blocks, neighbors, &mut quads);
    }

    // Convert quads to mesh data
    quads_to_mesh(quads)
}

/// Build faces for a specific direction using greedy algorithm.
fn build_faces_for_direction(
    dir: FaceDir,
    cx: i32,
    cz: i32,
    base_x: i32,
    base_z: i32,
    blocks: &[u8],
    neighbors: &dyn NeighborAccess,
    quads: &mut Vec<Quad>,
) {
    // For each face direction, we need a 2D grid of the perpendicular plane
    let (normal, u_axis, v_axis, u_size, v_size) = match dir {
        FaceDir::PositiveX | FaceDir::NegativeX => {
            ([1.0, 0.0, 0.0], Axis::Z, Axis::Y, CHUNK_SIZE, WORLD_HEIGHT as usize)
        }
        FaceDir::PositiveY | FaceDir::NegativeY => {
            ([0.0, 1.0, 0.0], Axis::X, Axis::Z, CHUNK_SIZE, CHUNK_SIZE)
        }
        FaceDir::PositiveZ | FaceDir::NegativeZ => {
            ([0.0, 0.0, 1.0], Axis::X, Axis::Y, CHUNK_SIZE, WORLD_HEIGHT as usize)
        }
    };

    let mut normal = normal;
    if matches!(dir, FaceDir::NegativeX | FaceDir::NegativeY | FaceDir::NegativeZ) {
        for n in normal.iter_mut() {
            *n = -*n;
        }
    }

    // Create a 2D mask of visible faces
    let mut mask = vec![false; u_size * v_size];
    let mut colors = vec![[0.0f32; 3]; u_size * v_size];

    // Fill the mask
    for v in 0..v_size {
        for u in 0..u_size {
            let (x, y, z, nx, ny, nz) = match dir {
                FaceDir::PositiveX => {
                    let x = cx * CHUNK_SIZE as i32 + u as i32;
                    let y = v as i32;
                    let z = base_z;
                    (x, y, z, x + 1, y, z)
                }
                FaceDir::NegativeX => {
                    let x = cx * CHUNK_SIZE as i32 + u as i32;
                    let y = v as i32;
                    let z = base_z;
                    (x, y, z, x - 1, y, z)
                }
                FaceDir::PositiveY => {
                    let x = base_x + u as i32;
                    let y = v as i32;
                    let z = cz * CHUNK_SIZE as i32;
                    (x, y, z, x, y + 1, z)
                }
                FaceDir::NegativeY => {
                    let x = base_x + u as i32;
                    let y = v as i32;
                    let z = cz * CHUNK_SIZE as i32;
                    (x, y, z, x, y - 1, z)
                }
                FaceDir::PositiveZ => {
                    let x = base_x + u as i32;
                    let y = v as i32;
                    let z = cz * CHUNK_SIZE as i32;
                    (x, y, z, x, y, z + 1)
                }
                FaceDir::NegativeZ => {
                    let x = base_x + u as i32;
                    let y = v as i32;
                    let z = cz * CHUNK_SIZE as i32;
                    (x, y, z, x, y, z - 1)
                }
            };

            // Check if block exists and face is visible
            let id = get_block(blocks, cx, cz, x, y, z);
            if id == block::AIR {
                continue;
            }

            let neighbor_id = if ny < 0 || ny >= WORLD_HEIGHT as i32 {
                block::AIR
            } else {
                neighbors.block_at(nx, ny, nz)
            };

            if !block::is_solid(neighbor_id) {
                mask[v * u_size + u] = true;
                colors[v * u_size + u] = block::face_color(id, normal[1]);
            }
        }
    }

    // Greedy merge: find rectangles of same-colored visible faces
    let mut visited = vec![false; u_size * v_size];

    for v in 0..v_size {
        for u in 0..u_size {
            let idx = v * u_size + u;
            if !mask[idx] || visited[idx] {
                continue;
            }

            let color = colors[idx];

            // Find width (u direction)
            let mut width = 1;
            while u + width < u_size {
                let next_idx = v * u_size + (u + width);
                if mask[next_idx] && !visited[next_idx] && colors[next_idx] == color {
                    width += 1;
                } else {
                    break;
                }
            }

            // Find height (v direction)
            let mut height = 1;
            'outer: while v + height < v_size {
                for du in 0..width {
                    let next_idx = (v + height) * u_size + (u + du);
                    if !mask[next_idx] || visited[next_idx] || colors[next_idx] != color {
                        break 'outer;
                    }
                }
                height += 1;
            }

            // Mark as visited
            for dv in 0..height {
                for du in 0..width {
                    visited[(v + dv) * u_size + (u + du)] = true;
                }
            }

            // Create quad
            let quad = create_quad(dir, cx, cz, u, v, width, height, normal, color);
            quads.push(quad);
        }
    }
}

/// Create a quad for a rectangle of faces.
fn create_quad(
    dir: FaceDir,
    cx: i32,
    cz: i32,
    u: usize,
    v: usize,
    width: usize,
    height: usize,
    normal: [f32; 3],
    color: [f32; 3],
) -> Quad {
    let base_x = cx * CHUNK_SIZE as i32;
    let base_z = cz * CHUNK_SIZE as i32;

    let (x0, y0, z0, x1, y1, z1) = match dir {
        FaceDir::PositiveX => {
            let x = base_x + u as i32;
            let y = v as i32;
            let z = base_z;
            (x + 1, y, z, x + 1, y + height as i32, z + width as i32)
        }
        FaceDir::NegativeX => {
            let x = base_x + u as i32;
            let y = v as i32;
            let z = base_z;
            (x, y, z, x, y + height as i32, z + width as i32)
        }
        FaceDir::PositiveY => {
            let x = base_x + u as i32;
            let y = v as i32;
            let z = base_z;
            (x, y + 1, z, x + width as i32, y + 1, z + height as i32)
        }
        FaceDir::NegativeY => {
            let x = base_x + u as i32;
            let y = v as i32;
            let z = base_z;
            (x, y, z, x + width as i32, y, z + height as i32)
        }
        FaceDir::PositiveZ => {
            let x = base_x + u as i32;
            let y = v as i32;
            let z = base_z + u as i32;
            (x, y, z + 1, x + width as i32, y + height as i32, z + 1)
        }
        FaceDir::NegativeZ => {
            let x = base_x + u as i32;
            let y = v as i32;
            let z = base_z + u as i32;
            (x, y, z, x + width as i32, y + height as i32, z)
        }
    };

    // Create 4 corners (counter-clockwise when viewed from outside)
    let corners = match dir {
        FaceDir::PositiveX | FaceDir::NegativeX => [
            [x0 as f32, y0 as f32, z0 as f32],
            [x0 as f32, y1 as f32, z0 as f32],
            [x0 as f32, y1 as f32, z1 as f32],
            [x0 as f32, y0 as f32, z1 as f32],
        ],
        FaceDir::PositiveY | FaceDir::NegativeY => [
            [x0 as f32, y0 as f32, z0 as f32],
            [x1 as f32, y0 as f32, z0 as f32],
            [x1 as f32, y0 as f32, z1 as f32],
            [x0 as f32, y0 as f32, z1 as f32],
        ],
        FaceDir::PositiveZ | FaceDir::NegativeZ => [
            [x0 as f32, y0 as f32, z0 as f32],
            [x1 as f32, y0 as f32, z0 as f32],
            [x1 as f32, y1 as f32, z0 as f32],
            [x0 as f32, y1 as f32, z0 as f32],
        ],
    };

    // Simple UV mapping (will be improved with texture atlas)
    let uvs = [
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
    ];

    Quad {
        corners,
        normal,
        color,
        uvs,
    }
}

/// Convert quads to mesh data.
fn quads_to_mesh(quads: Vec<Quad>) -> MeshData {
    let mut mesh = MeshData::default();

    for quad in quads {
        let base = mesh.vertices.len() as u32;

        // Add 4 vertices
        for i in 0..4 {
            mesh.vertices.push(Vertex {
                pos: quad.corners[i],
                normal: quad.normal,
                color: [quad.color[0], quad.color[1], quad.color[2], 1.0],
            });
        }

        // Add 2 triangles (6 indices)
        mesh.indices.extend_from_slice(&[
            base, base + 1, base + 2,
            base, base + 2, base + 3,
        ]);
    }

    mesh
}

/// Axis enum for face direction mapping.
#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
    Z,
}

/// Get block at world coordinates, handling chunk boundaries.
fn get_block(blocks: &[u8], cx: i32, cz: i32, x: i32, y: i32, z: i32) -> u8 {
    // This is a simplified version - in practice, we need access to neighbor chunks
    // For now, assume all queries are within the same chunk
    if x < cx * CHUNK_SIZE as i32 || x >= (cx + 1) * CHUNK_SIZE as i32 ||
       z < cz * CHUNK_SIZE as i32 || z >= (cz + 1) * CHUNK_SIZE as i32 {
        return block::AIR; // Outside chunk = air
    }

    let lx = (x - cx * CHUNK_SIZE as i32) as usize;
    let lz = (z - cz * CHUNK_SIZE as i32) as usize;

    if y < 0 || y >= WORLD_HEIGHT as i32 {
        return block::AIR;
    }

    let idx = lx + lz * CHUNK_SIZE + y as usize * CHUNK_AREA;
    if idx < blocks.len() {
        blocks[idx]
    } else {
        block::AIR
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::mesh::NeighborAccess;

    struct AirNeighbor;
    impl NeighborAccess for AirNeighbor {
        fn block_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            block::AIR
        }
    }

    struct SolidNeighbor;
    impl NeighborAccess for SolidNeighbor {
        fn block_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            block::ids::STONE
        }
    }

    #[test]
    fn single_block_greedy() {
        let mut blocks = vec![block::AIR; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        // Place a single block at (5, 5, 10)
        let idx = 5 + 5 * CHUNK_SIZE + 10 * CHUNK_AREA;
        blocks[idx] = block::ids::STONE;

        let mesh = build_mesh_greedy(0, 0, &blocks, &AirNeighbor);

        // Single block should produce 6 faces = 6 quads = 24 vertices
        assert_eq!(mesh.vertices.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
    }

    #[test]
    fn plane_greedy() {
        let mut blocks = vec![block::AIR; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        // Fill a 4x4 plane at y=10
        for y in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                let idx = y + z * CHUNK_SIZE + 10 * CHUNK_AREA;
                blocks[idx] = block::ids::STONE;
            }
        }

        let mesh = build_mesh_greedy(0, 0, &blocks, &AirNeighbor);

        // Should be much more efficient than naive (which would produce
        // 16*16*6 = 1536 faces for top and bottom alone)
        // Greedy should produce 2 large quads for top/bottom + edges
        assert!(mesh.vertices.len() < 1000, "Greedy mesh should be efficient");
    }

    #[test]
    fn surrounded_block_no_faces() {
        let mut blocks = vec![block::AIR; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        blocks.fill(block::ids::STONE);

        let mesh = build_mesh_greedy(0, 0, &blocks, &SolidNeighbor);

        // Should only have top and bottom faces (chunk boundaries)
        // 16x16 top + 16x16 bottom = 512 faces max, but greedy should combine
        assert!(mesh.vertices.len() < 2048);
    }
}
