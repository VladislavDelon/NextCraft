//! Greedy meshing for voxel chunks.
//!
//! Replaces naive per-face meshing by merging coplanar, same-material
//! faces into single quads. For each of the 6 face directions we iterate
//! per-slice (fixed axis) and run a 2D rectangle merge over the remaining
//! two axes. Neighbor visibility uses [`NeighborAccess`], so faces on
//! chunk borders are culled exactly like in the naive mesher.
//!
//! Winding order matches `mesh::FACES` so the result is interchangeable
//! with `mesh::build_mesh` output.

use crate::block;
use crate::world::mesh::{MeshData, NeighborAccess, Vertex};
use crate::world::{CHUNK_AREA, CHUNK_SIZE, WORLD_HEIGHT};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    Px,
    Nx,
    Py,
    Ny,
    Pz,
    Nz,
}

impl Dir {
    fn normal(self) -> [f32; 3] {
        match self {
            Dir::Px => [1.0, 0.0, 0.0],
            Dir::Nx => [-1.0, 0.0, 0.0],
            Dir::Py => [0.0, 1.0, 0.0],
            Dir::Ny => [0.0, -1.0, 0.0],
            Dir::Pz => [0.0, 0.0, 1.0],
            Dir::Nz => [0.0, 0.0, -1.0],
        }
    }

    fn step(self) -> (i32, i32, i32) {
        match self {
            Dir::Px => (1, 0, 0),
            Dir::Nx => (-1, 0, 0),
            Dir::Py => (0, 1, 0),
            Dir::Ny => (0, -1, 0),
            Dir::Pz => (0, 0, 1),
            Dir::Nz => (0, 0, -1),
        }
    }
}

const DIRS: [Dir; 6] = [Dir::Px, Dir::Nx, Dir::Py, Dir::Ny, Dir::Pz, Dir::Nz];

/// Build a chunk mesh with greedy rectangle merging.
pub fn build_mesh_greedy(
    cx: i32,
    cz: i32,
    blocks: &[u8],
    neighbors: &dyn NeighborAccess,
) -> MeshData {
    let mut mesh = MeshData::default();
    let base_x = cx * CHUNK_SIZE as i32;
    let base_z = cz * CHUNK_SIZE as i32;

    for &dir in &DIRS {
        build_dir(dir, base_x, base_z, blocks, neighbors, &mut mesh);
    }
    mesh
}

/// Local block lookup inside the chunk. `lx/lz` in 0..16, `y` in 0..64.
#[inline]
fn local(blocks: &[u8], lx: i32, lz: i32, y: i32) -> u8 {
    if y < 0 || y >= WORLD_HEIGHT as i32 {
        return block::AIR;
    }
    let i = lx as usize + lz as usize * CHUNK_SIZE + y as usize * CHUNK_AREA;
    blocks[i]
}

/// World-space block lookup through the neighbor accessor.
#[inline]
fn world_at(neighbors: &dyn NeighborAccess, wx: i32, wy: i32, wz: i32) -> u8 {
    if wy < 0 || wy >= WORLD_HEIGHT as i32 {
        return block::AIR;
    }
    neighbors.block_at(wx, wy, wz)
}

/// Greedy merge for one face direction.
///
/// `fixed_axis`: 0=X, 1=Y, 2=Z — the axis normal to the faces.
/// For each slice along that axis we build a 2D mask over the other two
/// axes and merge rectangles of equal block id.
fn build_dir(
    dir: Dir,
    base_x: i32,
    base_z: i32,
    blocks: &[u8],
    neighbors: &dyn NeighborAccess,
    mesh: &mut MeshData,
) {
    let (sx, sy, sz) = dir.step();
    let normal = dir.normal();

    // Axes layout per direction:
    //   X faces: slice over lx (0..16); grid u=lz(0..16), v=y(0..64)
    //   Y faces: slice over ly (0..64); grid u=lx(0..16), v=lz(0..16)
    //   Z faces: slice over lz (0..16); grid u=lx(0..16), v=y(0..64)
    let (fixed_count, u_count, v_count) = match dir {
        Dir::Px | Dir::Nx => (CHUNK_SIZE, CHUNK_SIZE, WORLD_HEIGHT),
        Dir::Py | Dir::Ny => (WORLD_HEIGHT, CHUNK_SIZE, CHUNK_SIZE),
        Dir::Pz | Dir::Nz => (CHUNK_SIZE, CHUNK_SIZE, WORLD_HEIGHT),
    };

    for slice in 0..fixed_count as i32 {
        // mask[v * u_count + u] = block_id + 1 (0 = no visible face)
        let mut mask = vec![0u16; u_count * v_count];

        for v in 0..v_count as i32 {
            for u in 0..u_count as i32 {
                // Map (slice,u,v) to local chunk coords (lx,ly,lz).
                let (lx, ly, lz) = match dir {
                    Dir::Px | Dir::Nx => (slice, v, u),
                    Dir::Py | Dir::Ny => (u, slice, v),
                    Dir::Pz | Dir::Nz => (u, v, slice),
                };
                let id = local(blocks, lx, lz, ly);
                if id == block::AIR {
                    continue;
                }
                // Neighbor one step along the face normal (world coords).
                let wx = base_x + lx;
                let wy = ly;
                let wz = base_z + lz;
                let nid = world_at(neighbors, wx + sx, wy + sy, wz + sz);
                if block::face_hidden(id, nid) {
                    continue;
                }
                mask[v as usize * u_count + u as usize] = id as u16 + 1;
            }
        }

        // Greedy rectangle merge over the 2D mask.
        let mut used = vec![false; u_count * v_count];
        for v in 0..v_count as i32 {
            for u in 0..u_count as i32 {
                let idx = v as usize * u_count + u as usize;
                let tag = mask[idx];
                if tag == 0 || used[idx] {
                    continue;
                }
                // Expand width along u.
                let mut w = 1usize;
                while u as usize + w < u_count
                    && mask[v as usize * u_count + u as usize + w] == tag
                    && !used[v as usize * u_count + u as usize + w]
                {
                    w += 1;
                }
                // Expand height along v.
                let mut h = 1usize;
                'grow: while v as usize + h < v_count {
                    for du in 0..w {
                        let ni = (v as usize + h) * u_count + u as usize + du;
                        if mask[ni] != tag || used[ni] {
                            break 'grow;
                        }
                    }
                    h += 1;
                }
                for dv in 0..h {
                    for du in 0..w {
                        used[(v as usize + dv) * u_count + u as usize + du] = true;
                    }
                }
                emit_quad(
                    dir,
                    slice,
                    u,
                    v,
                    w,
                    h,
                    base_x,
                    base_z,
                    normal,
                    (tag - 1) as u8,
                    mesh,
                );
            }
        }
    }
}

/// Emit one quad (4 vertices + 6 indices) for a merged rectangle.
/// Corner order replicates `mesh::FACES` for the same direction.
#[allow(clippy::too_many_arguments)]
fn emit_quad(
    dir: Dir,
    slice: i32,
    u: i32,
    v: i32,
    w: usize,
    h: usize,
    base_x: i32,
    base_z: i32,
    normal: [f32; 3],
    block_id: u8,
    mesh: &mut MeshData,
) {
    // World-space AABB of the quad (zero thickness along face normal).
    let (x0, y0, z0, x1, y1, z1) = match dir {
        Dir::Px | Dir::Nx => {
            // slice=lx, u=lz, v=y ; w along z, h along y
            let x = base_x + slice;
            (
                x + if dir == Dir::Px { 1 } else { 0 },
                v,
                base_z + u,
                x + if dir == Dir::Px { 1 } else { 0 },
                v + h as i32,
                base_z + u + w as i32,
            )
        }
        Dir::Py | Dir::Ny => {
            // slice=ly, u=lx, v=lz ; w along x, h along z
            let y = slice;
            (
                base_x + u,
                y + if dir == Dir::Py { 1 } else { 0 },
                base_z + v,
                base_x + u + w as i32,
                y + if dir == Dir::Py { 1 } else { 0 },
                base_z + v + h as i32,
            )
        }
        Dir::Pz | Dir::Nz => {
            // slice=lz, u=lx, v=y ; w along x, h along y
            let z = base_z + slice;
            (
                base_x + u,
                v,
                z + if dir == Dir::Pz { 1 } else { 0 },
                base_x + u + w as i32,
                v + h as i32,
                z + if dir == Dir::Pz { 1 } else { 0 },
            )
        }
    };
    let (fx0, fy0, fz0) = (x0 as f32, y0 as f32, z0 as f32);
    let (fx1, fy1, fz1) = (x1 as f32, y1 as f32, z1 as f32);

    // Corner order identical to mesh::FACES per direction.
    let corners: [[f32; 3]; 4] = match dir {
        Dir::Px => [
            [fx1, fy0, fz1],
            [fx1, fy0, fz0],
            [fx1, fy1, fz0],
            [fx1, fy1, fz1],
        ],
        Dir::Nx => [
            [fx0, fy0, fz0],
            [fx0, fy0, fz1],
            [fx0, fy1, fz1],
            [fx0, fy1, fz0],
        ],
        Dir::Py => [
            [fx0, fy1, fz1],
            [fx1, fy1, fz1],
            [fx1, fy1, fz0],
            [fx0, fy1, fz0],
        ],
        Dir::Ny => [
            [fx0, fy0, fz0],
            [fx1, fy0, fz0],
            [fx1, fy0, fz1],
            [fx0, fy0, fz1],
        ],
        Dir::Pz => [
            [fx0, fy0, fz1],
            [fx1, fy0, fz1],
            [fx1, fy1, fz1],
            [fx0, fy1, fz1],
        ],
        Dir::Nz => [
            [fx1, fy0, fz0],
            [fx0, fy0, fz0],
            [fx0, fy1, fz0],
            [fx1, fy1, fz0],
        ],
    };

    let base = mesh.vertices.len() as u32;
    for c in corners {
        mesh.vertices.push(Vertex {
            pos: c,
            normal,
            color: [1.0, 1.0, 1.0, 1.0],
            uv: crate::atlas::face_uv(c, normal),
            tile: crate::atlas::layer_for(block_id, normal[1]) as f32,
        });
    }
    mesh.indices.extend_from_slice(&[
        base,
        base + 1,
        base + 2,
        base,
        base + 2,
        base + 3,
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::mesh::NeighborAccess;

    struct AirN;
    impl NeighborAccess for AirN {
        fn block_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            block::AIR
        }
    }
    struct StoneN;
    impl NeighborAccess for StoneN {
        fn block_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            block::ids::STONE
        }
    }

    fn blocks_with(entries: &[(usize, u8)]) -> Vec<u8> {
        let mut b = vec![block::AIR; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        for &(i, id) in entries {
            b[i] = id;
        }
        b
    }

    fn idx3(lx: i32, lz: i32, y: i32) -> usize {
        lx as usize + lz as usize * CHUNK_SIZE + y as usize * CHUNK_AREA
    }

    #[test]
    fn single_block_emits_6_quads() {
        let blocks = blocks_with(&[(idx3(5, 5, 10), block::ids::STONE)]);
        let mesh = build_mesh_greedy(0, 0, &blocks, &AirN);
        // 6 faces, each a quad = 4 verts + 6 indices.
        assert_eq!(mesh.vertices.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
    }

    #[test]
    fn full_plane_merges_to_few_quads() {
        // 16x16 layer of stone at y=10 — top face should merge into
        // a handful of quads, not 256 faces.
        let mut entries = Vec::new();
        for z in 0..CHUNK_SIZE as i32 {
            for x in 0..CHUNK_SIZE as i32 {
                entries.push((idx3(x, z, 10), block::ids::STONE));
            }
        }
        let blocks = blocks_with(&entries);
        let mesh = build_mesh_greedy(0, 0, &blocks, &AirN);
        // Naive would emit 16*16*2(top+bottom)*4 = 2048 verts for just
        // the two big faces. Greedy should be far below that.
        assert!(
            mesh.vertices.len() < 2048,
            "expected merged mesh, got {} verts",
            mesh.vertices.len()
        );
        // And it must still be non-trivial (plane has faces).
        assert!(mesh.vertices.len() >= 8);
    }

    #[test]
    fn buried_block_emits_no_faces() {
        // Stone fully surrounded by stone via neighbor accessor.
        let blocks = blocks_with(&[(idx3(8, 8, 10), block::ids::STONE)]);
        let mesh = build_mesh_greedy(0, 0, &blocks, &StoneN);
        // Neighbor is solid on every side → the only possibly visible
        // faces are those facing outside the chunk at y bounds? No:
        // neighbor accessor returns STONE everywhere including above
        // WORLD_HEIGHT is handled as AIR only for wy out of range.
        // y=10 is interior, so all 6 neighbors are stone → 0 faces.
        assert_eq!(mesh.vertices.len(), 0);
    }

    #[test]
    fn matches_naive_face_count_for_single_block() {
        let blocks = blocks_with(&[(idx3(3, 3, 20), block::ids::GRASS)]);
        let greedy = build_mesh_greedy(0, 0, &blocks, &AirN);
        let naive = super::super::mesh::build_mesh(0, 0, &blocks, &AirN);
        assert_eq!(greedy.vertices.len(), naive.vertices.len());
        assert_eq!(greedy.indices.len(), naive.indices.len());
    }
}
