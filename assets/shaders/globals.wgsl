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
    let scaled = clamp(normalized, 0.0, 0.999_999) * f32(SPECTRUM_BAND_COUNT);
    let index = u32(scaled);
    let fraction = scaled - f32(index);
    let low = spectrum[index];
    let high = spectrum[min(index + 1u, SPECTRUM_BAND_COUNT - 1u)];
    return mix(low, high, fraction);
}
