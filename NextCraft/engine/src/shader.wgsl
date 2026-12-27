// NextCraft Engine — voxel shader (WGSL).
// Текстурный атлас (2D array) + face-based shading + солнце + туман.

struct Uniforms {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>, // xyz = позиция глаз
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

@group(0) @binding(1)
var atlas_tex: texture_2d_array<f32>;

@group(0) @binding(2)
var atlas_smp: sampler;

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
    @location(1) world: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tile: f32,
};

const SUN_DIR = vec3<f32>(-0.45, -1.0, -0.35);

// Яркость по осям нормали: верх brightest, ±x темнее, ±z средне, низ darkest.
fn face_brightness(n: vec3<f32>) -> f32 {
    let an = abs(n);
    if an.y > 0.5 {
        return select(0.5, 1.0, n.y > 0.0);
    }
    if an.x > 0.5 {
        return 0.6;
    }
    return 0.8;
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = uniforms.view_proj * vec4<f32>(in.pos, 1.0);
    out.world = in.pos;
    let sun = max(dot(normalize(in.nrm), normalize(SUN_DIR)), 0.0);
    let light = 0.72 + 0.28 * sun;
    out.color = vec4<f32>(in.col.rgb * face_brightness(in.nrm) * light, in.col.a);
    out.uv = in.uv;
    out.tile = in.tile;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let tex = textureSample(atlas_tex, atlas_smp, in.uv, u32(in.tile + 0.5));
    // Текстура даёт альбедо; vertex color — только освещение/тинт.
    let lit = vec3<f32>(tex.rgb) * in.color.rgb;
    let alpha = tex.a * in.color.a;
    let dist = length(in.world - uniforms.cam_pos.xyz);
    // Экспоненциальный туман до цвета неба.
    let fog = 1.0 - exp(-dist * dist * 0.000045);
    let fog_color = vec3<f32>(0.56, 0.66, 0.82);
    let rgb = mix(lit, fog_color, clamp(fog, 0.0, 1.0));
    return vec4<f32>(rgb, alpha);
}
