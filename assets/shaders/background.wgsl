// Background pass.
// Draws the static mood background, an optional NV12 video plane converted
// from limited-range BT.709 to linear light, or a 3D depth-parallax field.

struct BackgroundParams {
    // 0 = solid colour, 1 = NV12 video, 2 = depth parallax
    mode: u32,
    _padding: vec3<u32>,
    // Parallax strength in normalized units.
    parallax: f32,
    // Tint applied over the generated background.
    tint: vec4<f32>,
};

@group(1) @binding(0) var<uniform> background: BackgroundParams;
@group(1) @binding(1) var video_y: texture_2d<f32>;
@group(1) @binding(2) var video_uv: texture_2d<f32>;
@group(1) @binding(3) var video_sampler: sampler;

// Limited-range BT.709 YUV code values to linear-light RGB.
fn nv12_to_linear(y_code: f32, uv_code: vec2<f32>) -> vec3<f32> {
    let y = (y_code * 255.0 - 16.0) / 219.0;
    let uv = (uv_code * 255.0 - vec2<f32>(128.0)) / 224.0;
    let nonlinear = vec3<f32>(
        y + 1.5748 * uv.y,
        y - 0.1873 * uv.x - 0.4681 * uv.y,
        y + 1.8556 * uv.x
    );
    let power_input = max((nonlinear + vec3<f32>(0.099)) / 1.099, vec3<f32>(0.0));
    return select(
        nonlinear / 4.5,
        pow(power_input, vec3<f32>(1.0 / 0.45)),
        nonlinear >= vec3<f32>(0.081)
    );
}

// Procedural depth field used by the parallax background mode.
fn depth_field(uv: vec2<f32>) -> f32 {
    let scaled = uv * vec2<f32>(6.0, 3.0);
    let cell = floor(scaled);
    let local = fract(scaled);
    let seed = fract(sin(dot(cell, vec2<f32>(12.9898, 78.233))) * 43758.5453);
    let pulse = 0.5 + 0.5 * sin(globals.time_ms * 0.001 + seed * 6.2831);
    let height = mix(seed, pulse, 0.35);
    return height * (1.0 - local.x * local.y * 0.5);
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    var color: vec3<f32>;

    if background.mode == 1u {
        // NV12 video: the UV plane is half resolution and interleaved U/V.
        let y_sample = textureSample(video_y, video_sampler, uv).r;
        let uv_sample = textureSample(video_uv, video_sampler, uv).rg;
        color = nv12_to_linear(y_sample, uv_sample);
    } else if background.mode == 2u {
        // Depth parallax: sample the field twice with an offset driven by the
        // pointer-free parallax amount, then shade by the height difference.
        let shift = vec2<f32>(background.parallax, background.parallax * 0.35);
        let near = depth_field(uv);
        let far = depth_field(uv + shift);
        let relief = clamp((near - far) * 4.0 + 0.5, 0.0, 1.0);
        let base = mix(globals.palette_background.rgb, globals.palette_primary.rgb, relief * 0.6);
        color = base * (0.85 + 0.15 * relief);
    } else {
        // Solid mood background with a slow audio-reactive gradient.
        let energy = spectrum_at(0.35);
        let gradient = clamp(uv.y + energy * 0.15, 0.0, 1.0);
        color = mix(
            globals.palette_background.rgb,
            globals.palette_secondary.rgb,
            gradient * 0.35
        );
    }

    color = mix(color, color * background.tint.rgb, background.tint.a);
    return vec4<f32>(color, 1.0);
}
