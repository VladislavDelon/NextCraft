# Stage E1.1 — Engine Stabilization & Rendering Optimization

Date: post-commit `244e6b2`. Hardware: Windows 11, NVIDIA GTX 1050 (Vulkan), 1600×900.

## 1. State before this stage

- `WorkerPool` (E1) coexisted with the legacy single-thread `Worker` — **both
  systems received the same chunk jobs every frame**, doubling CPU work and
  producing duplicate generations for identical positions.
- `WorkerPoolConfig::max_queue_size` was accepted but ignored — the limit was
  hardcoded to 4096 inside `PoolState::max_queue_size()`.
- Per-job `try_load` flag was ignored; only the pool-level flag applied.
- Greedy meshing existed but its first implementation had a broken axis
  mapping (u/v axes swapped, faces emitted on wrong slices) → the
  `single_block_greedy` test produced 0 vertices.
- No texture atlas: vertices carried a flat per-block RGB color.

## 2. What was implemented

### Worker pool unification
- Removed the legacy `Job`/`JobResult`/`Worker` types, the `World::worker`
  field, `World::poll_worker()` and the duplicate submission path in
  `app.rs::update_streaming`. `World::worker_pool` is now a direct field.
- Fixed `max_queue_size` to come from `WorkerPoolConfig` (stored in
  `PoolState`); removed the hardcoded helper.
- `process_job` now honors the per-job `try_load` flag AND-ed with the
  pool-level `try_load_from_disk`.

### Greedy meshing — fixed and enabled by default
- Rewrote `world/greedy.rs`: for each of the 6 face directions, iterate
  per-slice along the face normal and run a 2D rectangle merge over the
  remaining axes. Neighbor visibility goes through `NeighborAccess`, so
  cross-chunk culling matches the naive mesher exactly.
- Corner order replicates `mesh::FACES`, so winding/culling is identical.
- Merging key = block id (material-compatible faces only).
- Tests (all passing):
  - `single_block_emits_6_quads` — 24 verts / 36 indices for one block.
  - `full_plane_merges_to_few_quads` — 16×16 plane merges far below naive.
  - `buried_block_emits_no_faces` — fully-surrounded block → 0 faces.
  - `matches_naive_face_count_for_single_block` — identical output for a
    lone block.
- CLI: greedy is now the **default**; `--naive-mesh` restores the old path.

### Texture atlas (texture_2d_array)
- New `engine/src/atlas.rs`: 32-layer `texture_2d_array`, 16×16 tiles,
  layer = `block_id*3 + face_kind` (top/side/bottom).
- Array chosen over a classic 2D atlas deliberately: greedy quads span
  multiple blocks and need per-block texture *repeat*; with an array layer
  the UVs are plain world coordinates with `Repeat` addressing — correct
  tiling, zero bleeding, per-layer mipmaps (5 levels, CPU box-filtered).
- All tiles generated procedurally from the `block.rs` palette (grass,
  dirt, stone, sand, log bark stripes, leaves, planks seams, snow,
  bedrock) — no external assets.
- `Vertex` gained `uv: [f32;2]` (world-space plane coords) and
  `tile: f32` (layer index); both meshers fill them via
  `atlas::face_uv` / `atlas::layer_for`.
- `gpu.rs`: atlas texture + trilinear sampler bound at group 0
  bindings 1–2; new vertex attributes loc 3 (uv) and loc 4 (tile).
- `shader.wgsl`: samples `texture_2d_array` in the fragment stage; vertex
  color is now a pure lighting multiplier (albedo comes from the atlas),
  face shading + sun + fog unchanged.

## 3. Benchmarks (real runs, `--bench 15`)

| Config | Mesher | Avg FPS | 1% low | Notes |
|---|---|---|---|---|
| RD 8, cold world | naive | 29.1 | 1986 ms | mesh backlog during stream |
| RD 8, cold world | greedy | **54.2** | 50.9 ms | stream finished ~2× faster |
| RD 12, cold world | naive | 54.8 | 34.0 ms | caught up mid-bench |
| RD 12, cold world | greedy | 54.0 | 49.5 ms | |

Steady-state FPS is vsync-capped at ~60 on this GPU at 1600×900; the
measurable win of greedy meshing is **mesh build throughput** — far fewer
vertices/indices per chunk, so streaming hitches and mesh-queue backlog
drop sharply (visible in the 1% low numbers during cold loads).

RAM stayed ~313–342 MB across all runs. Draw calls are per-chunk and
unchanged (~107 @ RD8, ~202–220 @ RD12 visible).

## 4. Tests

`cargo test --release`: **15/15 passing** (was 13/14 with the broken
greedy test). `cargo build --release`: clean; remaining warnings are
dead-code notes on pub API surface only.

## 5. Compatibility

- NCE1 chunk format untouched (`world/save.rs` unchanged).
- World gen, player physics, telemetry, autosave, launcher
  `--data-root/--world/--render-distance/--backend` contract unchanged.
- `--naive-mesh` flag provides an instant rollback path.

## 6. Known issues / not done

- Occlusion culling: not implemented — per-chunk frustum culling +
  distance cull already bound the draw set; real occlusion needs a
  hierarchical-Z or software rasterizer pass, deferred to a later stage.
- Render batching across chunks (single mega-buffer) not done — draw
  calls stay ~1/chunk; acceptable at current chunk counts.
- VRAM usage is not directly measurable via wgpu 24 without
  `Features::TIMESTAMP_QUERY`/memory heaps — reported as unavailable.
- `face_color()` in block.rs is now unused (kept for future tinting).

## 7. Recommendations next

- E2: lighting (per-vertex AO or a light propagation pass), water/
  transparent block layer (needs a second pipeline + blend state).
- Consider chunk mesh compression if vertex counts grow with new blocks.
