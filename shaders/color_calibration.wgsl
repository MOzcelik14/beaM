// Camera Color Calibration (RGB Primaries & Shadow Tint) shader pass for beaM.
// Operates in linear working space (linear Rec.2020).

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

struct ColorCalibrationUniforms {
    mat_col0: vec4<f32>,
    mat_col1: vec4<f32>,
    mat_col2: vec4<f32>,
    shadow_tint: f32, // -1.0 (green) to +1.0 (magenta)
    enabled: u32,
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var t_input: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u_params: ColorCalibrationUniforms;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(t_input));
    let tex_coords = vec2<i32>(clamp(in.uv * dims, vec2<f32>(0.0), dims - vec2<f32>(1.0)));
    let color = textureLoad(t_input, tex_coords, 0);

    if (u_params.enabled == 0u) {
        return color;
    }

    let cal_mat = mat3x3<f32>(
        u_params.mat_col0.xyz,
        u_params.mat_col1.xyz,
        u_params.mat_col2.xyz
    );
    var rgb = max(cal_mat * color.rgb, vec3<f32>(0.0));

    // Apply green <-> magenta tint weighted into deep shadows
    if (abs(u_params.shadow_tint) >= 1e-4) {
        let luma = dot(rgb, vec3<f32>(0.2627, 0.6780, 0.0593));
        let shadow_weight = smoothstep(0.35, 0.0, luma);
        let shift = u_params.shadow_tint * 0.08 * shadow_weight;
        rgb = max(
            vec3<f32>(rgb.r + shift * 0.5, rgb.g - shift, rgb.b + shift * 0.5),
            vec3<f32>(0.0),
        );
    }

    return vec4<f32>(rgb, color.a);
}
