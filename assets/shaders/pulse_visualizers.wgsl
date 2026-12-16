// Shared by the Scene pass in preview, HDR export and hot reload.
const PULSE_TAU: f32 = 6.28318530718;

fn pulse_energy() -> f32 {
    let beat = beat_metrics();
    return clamp(0.23 * beat.bass + 0.12 * beat.sub_bass + 0.26 * beat.rms
        + (0.48 + 0.32 * params.effects.y) * params.effects.x, 0.0, 1.0);
}

// Sample the spectrum at the requested number of bins, interpolating between
// them so the ECG line stays continuous. Circular modes use a periodic axis.
fn pulse_band(x: f32) -> f32 {
    let count = clamp(params.options.y, 128.0, 144.0);
    let index = clamp(x, 0.0, 1.0) * (count - 1.0);
    let bin = floor(index);
    return mix(spectrum_at((bin + 0.5) / count),
               spectrum_at(min(bin + 1.5, count - 0.5) / count), fract(index));
}

// Local, interpolated FFT contours for long, fine strokes. No frequency
// scrolling: the same position always represents the same part of the song.
fn spectral_curve(u: f32) -> f32 {
    let step = 1.0 / params.options.y;
    return pulse_band(u) * 0.50 + 0.25 * (pulse_band(u - step) + pulse_band(u + step));
}

fn heartbeat_triangle(x: f32, center: f32, width: f32) -> f32 {
    return max(1.0 - abs(x - center) / width, 0.0);
}

// Closest point on a finite segment. Extending the steep QRS slopes beyond
// their endpoints would make spurious vertical streaks at high volume.
fn heartbeat_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let edge = b - a;
    let t = clamp(dot(p - a, edge) / dot(edge, edge), 0.0, 1.0);
    return length(p - a - edge * t);
}

// Map the four deflections to sub-bass, bass, mid and treble. The contour
// between them is the live spectrum. With no signal there is no heartbeat.
fn heartbeat_distance(offset: f32, phase: f32, limit: f32, phase_rate: f32) -> f32 {
    let slot = fract(phase * 0.25) * 4.0;
    let i = u32(slot);
    let beat = beat_metrics();
    let group = select(select(beat.sub_bass, beat.bass, i == 1u),
                       select(beat.mid, beat.high, i == 3u), i >= 2u);
    let center = select(select(0.365, 0.535, i == 1u),
                        select(0.428, 0.510, i == 3u), i >= 2u);
    let signal = spectral_curve((floor(slot) + center) * 0.25);
    let variation = clamp(0.66 * signal + 0.34 * group, 0.0, 1.0);
    let local = fract(slot) - center + 0.450 - 0.034 * (variation - 0.5);
    let amplitude = limit * min(1.0, 0.43 * pulse_energy() + 0.79 * variation);
    let width = 1.0 / phase_rate;
    let p = vec2<f32>(width * local, offset);
    let q = vec2<f32>(width * 0.408, -0.22 * amplitude);
    let r = vec2<f32>(width * 0.450, amplitude);
    let s = vec2<f32>(width * 0.516, -(0.31 + 0.21 * variation) * amplitude);
    let after = vec2<f32>(width * 0.576, (0.07 + 0.16 * variation) * amplitude);
    let start = vec2<f32>(width * 0.382, 0.0);
    let end = vec2<f32>(width * 0.603, 0.0);
    let ripple = 0.14 * smoothstep(0.0, 1.0, heartbeat_triangle(local, 0.21, 0.070))
        + 0.24 * smoothstep(0.0, 1.0, heartbeat_triangle(local, 0.711, 0.104));
    let baseline = vec2<f32>(select(end.x, start.x, local < 0.49), 0.0);
    var d = select(abs(offset - amplitude * ripple), length(p - baseline), local > 0.382 && local < 0.603);
    d = min(d, heartbeat_segment(p, start, q));
    d = min(d, heartbeat_segment(p, q, r));
    d = min(d, heartbeat_segment(p, r, s));
    d = min(d, heartbeat_segment(p, s, after));
    return min(d, heartbeat_segment(p, after, end));
}

fn pulse_stroke(distance: f32, half_width: f32, tint: vec3<f32>, glow: f32) -> vec3<f32> {
    let px = clamp(fwidth(distance), 0.00035, 0.02);
    let core = 1.0 - smoothstep(max(half_width - px, 0.0), half_width + px, distance);
    let aura = exp(-distance / max(3.8 * half_width, 0.004));
    return 0.77 * core * tint + glow * aura * globals.palette_glow.rgb;
}

fn ecg_ring(p: vec2<f32>) -> vec3<f32> {
    let energy = pulse_energy();
    let radius = length(p);
    let a = atan2(p.y, p.x) / PULSE_TAU + 0.5;
    let band = spectral_curve(0.5 - 0.5 * cos(a * PULSE_TAU));
    let root = 0.238 + 0.037 * energy;
    let d = heartbeat_distance(radius - root - 0.047 * band, 4.0 * a, 0.165, 4.0 / (PULSE_TAU * root));
    let tint = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, 0.45 + 0.32 * cos(a * PULSE_TAU));
    let core_ring = pulse_stroke(abs(radius - root + 0.028), 0.00125, globals.palette_secondary.rgb, 0.14);
    return pulse_stroke(d, 0.0028, tint, 0.22 + 0.14 * energy) + 0.36 * core_ring;
}

fn ecg_line(p: vec2<f32>) -> vec3<f32> {
    let energy = pulse_energy();
    let half_width = globals.aspect_ratio * 0.46;
    let x = 0.5 + p.x / (2.0 * half_width);
    let clip = smoothstep(0.0, 0.11, x) * smoothstep(0.0, 0.11, 1.0 - x);
    let phase = 4.0 * x;
    let band = spectral_curve(x);
    let rate = 2.0 / half_width;
    let lead = heartbeat_distance(-p.y - 0.058 * band, phase, 0.24, rate);
    let ghost = heartbeat_distance(-p.y - 0.038 * band, phase + 0.095, 0.19, rate);
    let trail = min(1.0, 0.75 * band + 0.68 * energy);
    let tint = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, 0.24 + 0.68 * trail);
    let line = pulse_stroke(lead, 0.0025, tint, 0.20 + 0.13 * energy);
    let echo = pulse_stroke(ghost, 0.0014, globals.palette_secondary.rgb, 0.18);
    return clip * (line * (0.70 + 0.30 * trail) + 0.44 * trail * echo);
}

fn radial_spikes(p: vec2<f32>) -> vec3<f32> {
    let energy = pulse_energy();
    let radius = length(p);
    let a = atan2(p.y, p.x) / PULSE_TAU + 0.5;
    let count = params.options.y;
    let index = floor(a * count);
    let bin = (index + 0.5) / count;
    let band = pulse_band(0.5 - 0.5 * cos(bin * PULSE_TAU));
    let total = 0.005 + 0.166 * band + 0.046 * energy;
    let root = 0.238 + 0.032 * energy;
    let extent = radius - root;
    // Taper the bars into fine, sharp spines instead of the legacy flat caps.
    let inner = 0.39 * (1.0 - smoothstep(0.0, total, extent));
    let arc = (abs(fract(a * count) - 0.5) - inner) * radius * PULSE_TAU / count;
    let spikes = coverage(max(arc, max(-extent, extent - total)));
    let tint = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, smoothstep(0.0, total, extent));
    return 0.82 * spikes * tint + pulse_stroke(abs(extent + 0.018), 0.0019, globals.palette_secondary.rgb, 0.19);
}

fn dual_mirror_wave(p: vec2<f32>) -> vec3<f32> {
    let energy = pulse_energy();
    let half_width = globals.aspect_ratio * 0.47;
    let x = 0.5 + p.x / (2.0 * half_width);
    let edge = smoothstep(0.0, 0.16, x) * smoothstep(0.0, 0.16, 1.0 - x);
    let height = 0.008 + 0.218 * spectral_curve(x) + 0.047 * energy;
    let d = abs(abs(p.y) - height);
    let tint = mix(globals.palette_secondary.rgb, globals.palette_primary.rgb, smoothstep(-0.03, 0.03, -p.y));
    let line = pulse_stroke(d, 0.0029, tint, 0.23);
    let echo = pulse_stroke(abs(abs(p.y) - height * 0.72), 0.0015, globals.palette_accent.rgb, 0.15);
    return edge * (line + 0.31 * echo);
}

fn orbit_pulse_ring(p: vec2<f32>) -> vec3<f32> {
    let energy = pulse_energy();
    let angle = atan2(p.y, p.x);
    let radius = length(p);
    let base = 0.227 + 0.042 * energy;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < 3u; i += 1u) {
        let band = f32(i);
        let a = angle + band * 1.94;
        let spectrum = spectral_curve(0.5 - 0.5 * cos(a));
        let orbit = base + band * 0.053 + 0.019 * cos(2.0 * a)
            + (0.058 + 0.016 * energy) * spectrum;
        let gate = 0.34 + 0.66 * smoothstep(-0.9, 0.7, cos(a));
        let tint = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, band * 0.37);
        light += gate * pulse_stroke(abs(radius - orbit), 0.0024 - band * 0.00035, tint, 0.15);
    }
    return light;
}

