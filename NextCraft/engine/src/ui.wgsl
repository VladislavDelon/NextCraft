// NextCraft Engine — UI shader (WGSL).
// Вершины уже в NDC (z=0, w=1) — ортографическая проекция не нужна.

@group(0) @binding(0)
var ui_tex: texture_2d<f32>;

@group(0) @binding(1)
var ui_smp: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) col: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) tile: f32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = vec4<f32>(in.pos.xy, 0.0, 1.0);
    out.color = in.col;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let tex = textureSample(ui_tex, ui_smp, in.uv);
    return vec4<f32>(tex.rgb, tex.a * in.color.a);
}
