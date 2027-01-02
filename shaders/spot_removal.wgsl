// Non-destructive Spot Removal (Heal & Clone) shader pass for beaM.
// Operates in linear working space (linear Rec.2020) before tonal/color stages.

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

struct SpotEntry {
    target_source: vec4<f32>, // xy = target uv, zw = source uv
    params: vec4<f32>,        // x = radius (height-norm), y = feather, z = opacity, w = mode (0=heal, 1=clone)
};

struct SpotRemovalUniforms {
    count: u32,
    enabled: u32,
    aspect: f32, // full image width / height
    _pad0: f32,
    uv_offset: vec2<f32>,
    uv_scale: vec2<f32>,
    spots: array<SpotEntry, 32>,
};

@group(0) @binding(0) var t_input: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u_params: SpotRemovalUniforms;

fn sample_bilinear(uv: vec2<f32>, dims: vec2<f32>) -> vec4<f32> {
    let clamped = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let px = clamped * dims - vec2<f32>(0.5);
    let base = floor(px);
    let f = px - base;
    let i_base = vec2<i32>(base);
    let max_c = vec2<i32>(dims) - vec2<i32>(1);

    let c00 = textureLoad(t_input, clamp(i_base, vec2<i32>(0), max_c), 0);
    let c10 = textureLoad(t_input, clamp(i_base + vec2<i32>(1, 0), vec2<i32>(0), max_c), 0);
    let c01 = textureLoad(t_input, clamp(i_base + vec2<i32>(0, 1), vec2<i32>(0), max_c), 0);
    let c11 = textureLoad(t_input, clamp(i_base + vec2<i32>(1, 1), vec2<i32>(0), max_c), 0);

    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

fn full_to_local_uv(full_uv: vec2<f32>) -> vec2<f32> {
    let scale = max(u_params.uv_scale, vec2<f32>(1e-6));
    return (full_uv - u_params.uv_offset) / scale;
}

fn sample_ring_avg(center_full: vec2<f32>, radius: f32, aspect: f32, dims: vec2<f32>) -> vec3<f32> {
    let r = radius * 1.15;
    let dx = vec2<f32>(r / max(aspect, 1e-4), 0.0);
    let dy = vec2<f32>(0.0, r);
    let c0 = sample_bilinear(full_to_local_uv(center_full + dx), dims).rgb;
    let c1 = sample_bilinear(full_to_local_uv(center_full - dx), dims).rgb;
    let c2 = sample_bilinear(full_to_local_uv(center_full + dy), dims).rgb;
    let c3 = sample_bilinear(full_to_local_uv(center_full - dy), dims).rgb;
    return (c0 + c1 + c2 + c3) * 0.25;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(t_input));
    let tex_coords = vec2<i32>(clamp(in.uv * dims, vec2<f32>(0.0), dims - vec2<f32>(1.0)));
    var color = textureLoad(t_input, tex_coords, 0);

    if (u_params.enabled == 0u || u_params.count == 0u) {
        return color;
    }

    let aspect = max(u_params.aspect, 1e-4);
    let count = min(u_params.count, 32u);
    let full_uv = u_params.uv_offset + in.uv * u_params.uv_scale;

    for (var i = 0u; i < count; i = i + 1u) {
        let spot = u_params.spots[i];
        let dst_uv = spot.target_source.xy;
        let src_center = spot.target_source.zw;
        let radius = max(spot.params.x, 1e-4);
        let feather = clamp(spot.params.y, 0.0, 1.0);
        let opacity = clamp(spot.params.z, 0.0, 1.0);
        let is_clone = spot.params.w > 0.5;

        let delta_uv = full_uv - dst_uv;
        let iso = vec2<f32>(delta_uv.x * aspect, delta_uv.y);
        let dist = length(iso);

        if (dist < radius && opacity > 1e-4) {
            let inner = radius * (1.0 - feather);
            let edge = 1.0 - smoothstep(inner, radius, dist);
            let alpha = opacity * edge;

            let src_uv = full_to_local_uv(src_center + delta_uv);
            let src_rgb = sample_bilinear(src_uv, dims).rgb;
            var patched = src_rgb;

            if (!is_clone) {
                let target_avg = sample_ring_avg(dst_uv, radius, aspect, dims);
                let source_avg = sample_ring_avg(src_center, radius, aspect, dims);
                patched = max(src_rgb + (target_avg - source_avg), vec3<f32>(0.0));
            }

            color = vec4<f32>(mix(color.rgb, patched, alpha), color.a);
        }
    }

    return color;
}
