// Shared global uniforms for every render-graph pass.
// The uniform buffer is bound at @group(0) @binding(0) and the spectrum
// storage buffer at @group(0) @binding(1).

struct Globals {
    time_ms: f32,
    delta_ms: f32,
    frame_index: u32,
    aspect_ratio: f32,
    palette_background: vec4<f32>,
    palette_primary: vec4<f32>,
    palette_secondary: vec4<f32>,
    palette_accent: vec4<f32>,
    palette_text: vec4<f32>,
    palette_glow: vec4<f32>,
};

struct BeatMetrics {
    sub_bass: f32,
    bass: f32,
    mid: f32,
    high: f32,
    rms: f32,
    onset: f32,
};

struct LayerTransform {
    translation: vec2<f32>,
    scale: vec2<f32>,
    rotation: f32,
    opacity: f32,
};

const SPECTRUM_BAND_COUNT: u32 = 256u;

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> spectrum: array<f32>;

// The beat metrics follow the 256 spectrum bands in the same storage buffer.
fn beat_metrics() -> BeatMetrics {
    let base = SPECTRUM_BAND_COUNT;
    return BeatMetrics(
        spectrum[base + 0u],
        spectrum[base + 1u],
        spectrum[base + 2u],
        spectrum[base + 3u],
        spectrum[base + 4u],
        spectrum[base + 5u],
    );
}

// Spectrum energy in [0,1] for a normalized position along the band axis.
fn spectrum_at(normalized: f32) -> f32 {
    let scaled = clamp(normalized, 0.0, 1.0) * f32(SPECTRUM_BAND_COUNT - 1u);
    let index = u32(scaled);
    let fraction = scaled - f32(index);
    let low = spectrum[index];
    let high = spectrum[min(index + 1u, SPECTRUM_BAND_COUNT - 1u)];
    return mix(low, high, fraction);
}

struct DrawParams {
    options: vec4<f32>,
    color: vec4<f32>,
    transform: vec4<f32>, // translation in UV units, scale XY
    effects: vec4<f32>,   // rotation, opacity, overlay flag, premultiplied source flag
};
@group(1) @binding(0) var<uniform> params: DrawParams;
@group(1) @binding(1) var source_texture: texture_2d<f32>;
@group(1) @binding(2) var auxiliary: texture_2d<f32>;
@group(1) @binding(3) var backdrop: texture_2d<f32>;
@group(1) @binding(4) var linear_sampler: sampler;

// Same signed distance for the photo crop and any scene lights that avoid it.
fn center_tile_distance(p: vec2<f32>, half_size: f32, shape: f32) -> f32 {
    let radius = select(0.0, half_size * 0.23, shape == 2.0);
    let q = abs(p) - (half_size - radius);
    let box_sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    return select(box_sd, length(p) - half_size, shape == 3.0);
}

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
