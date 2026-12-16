// Shared by the Scene pass in preview, HDR export and hot reload.
const PULSE_TAU: f32 = 6.28318530718;

fn pulse_energy() -> f32 {
    let beat = beat_metrics();
    return clamp(0.34 * beat.bass + 0.14 * beat.sub_bass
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

fn heartbeat_triangle(x: f32, center: f32, width: f32) -> f32 {
    return max(1.0 - abs(x - center) / width, 0.0);
}

fn heartbeat_spike(x: f32, center: f32, rise: f32, fall: f32) -> f32 {
    let width = select(rise, fall, x >= center);
    return max(1.0 - abs(x - center) / width, 0.0);
}

// Graphic P, Q, R, S and T deflections; this is not a medical ECG signal.
// The crest rises sharply, falls more steeply into S, and can rebound once.
fn heartbeat_shape(local: f32, variation: f32) -> f32 {
    return 0.14 * smoothstep(0.0, 1.0, heartbeat_triangle(local, 0.21, 0.070))
        - 0.22 * heartbeat_spike(local, 0.408, 0.021, 0.027)
        + heartbeat_spike(local, 0.450, 0.025, 0.040 + 0.009 * variation)
        - (0.31 + 0.21 * variation) * heartbeat_spike(local, 0.516, 0.025, 0.045)
        + (0.07 + 0.16 * variation) * heartbeat_spike(local, 0.576, 0.022, 0.027)
        + 0.24 * smoothstep(0.0, 1.0, heartbeat_triangle(local, 0.692, 0.104));
}

// Four differently accented and spaced pulses. The period of four makes the
// circular seam exact; time variation is continuous and independent of seeks.
fn heartbeat_distance(offset: f32, phase: f32, base: f32, limit: f32, phase_rate: f32, time: f32) -> f32 {
    let cycle = floor(phase);
    let slot = cycle - 4.0 * floor(cycle * 0.25);
    var center: f32;
    var accent: f32;
    switch u32(slot) {
        case 0u: { center = 0.365; accent = 1.42; }
        case 1u: { center = 0.535; accent = 0.46; }
        case 2u: { center = 0.428; accent = 1.02; }
        default: { center = 0.510; accent = 0.63; }
    }
    let variation = 0.5 + 0.5 * sin(0.93 * time + 1.87 * slot);
    let local = fract(phase) - center + 0.450 - 0.025 * (variation - 0.5);
    let amplitude = min(limit, base * accent * (0.90 + 0.22 * variation));
    let wave = heartbeat_shape(local, variation);
    // Approximate perpendicular distance so the sharp edges stay narrow.
    let slope = (heartbeat_shape(local + 0.001, variation) - wave) * (1000.0 * amplitude * phase_rate);
    return abs(offset - amplitude * wave) * inverseSqrt(1.0 + slope * slope);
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
    let t = globals.time_ms * 0.001;
    let band = pulse_band(0.5 - 0.5 * cos(a * PULSE_TAU));
    let root = 0.238 + 0.037 * energy;
    let phase = 4.0 * a - t * 1.52;
    let base = 0.055 + 0.071 * energy + 0.029 * band;
    let d = heartbeat_distance(radius - root, phase, base, 0.176, 4.0 / (PULSE_TAU * root), t);
    let tint = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, 0.45 + 0.32 * cos(a * PULSE_TAU));
    let core_ring = pulse_stroke(abs(radius - root + 0.028), 0.00125, globals.palette_secondary.rgb, 0.14);
    return pulse_stroke(d, 0.0028, tint, 0.22 + 0.14 * energy) + 0.36 * core_ring;
}

fn ecg_line(p: vec2<f32>) -> vec3<f32> {
    let energy = pulse_energy();
    let half_width = globals.aspect_ratio * 0.46;
    let x = 0.5 + p.x / (2.0 * half_width);
    let clip = smoothstep(0.0, 0.11, x) * smoothstep(0.0, 0.11, 1.0 - x);
    let t = globals.time_ms * 0.001;
    let phase = 4.0 * x - t * 1.94;
    let base = 0.058 + 0.130 * energy + 0.054 * pulse_band(x);
    let rate = 2.0 / half_width;
    let lead = heartbeat_distance(-p.y, phase, base, 0.25, rate, t);
    let ghost = heartbeat_distance(-p.y, phase + 0.095, base * 0.82, 0.20, rate, t);
    let sweep = fract(t * 0.28 + 0.3);
    let tail_age = fract(sweep - x);
    // Soften the sweep reset while keeping the whole trace readable.
    let trail = exp(-7.0 * tail_age) * smoothstep(0.0, 0.024, tail_age);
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
    let total = 0.027 + 0.12 * band + 0.09 * energy;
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
    let spectrum = pulse_band(x);
    let t = globals.time_ms * 0.001;
    let phase = x * 22.0 - t * 3.2;
    let ripple = 0.6 + 0.28 * sin(phase) + 0.12 * sin(phase * 1.67 + 1.7);
    let height = 0.034 + (0.044 + 0.165 * spectrum + 0.091 * energy) * ripple;
    let d = abs(abs(p.y) - height);
    let tint = mix(globals.palette_secondary.rgb, globals.palette_primary.rgb, smoothstep(-0.03, 0.03, -p.y));
    let line = pulse_stroke(d, 0.0029, tint, 0.23);
    let echo = pulse_stroke(abs(abs(p.y) - height * 0.72), 0.0015, globals.palette_accent.rgb, 0.15);
    return edge * (line + 0.31 * echo);
}

fn orbit_pulse_ring(p: vec2<f32>) -> vec3<f32> {
    let energy = pulse_energy();
    let t = globals.time_ms * 0.001;
    let angle = atan2(p.y, p.x);
    let radius = length(p);
    let base = 0.227 + 0.042 * energy;
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < 3u; i += 1u) {
        let band = f32(i);
        let a = angle - t * (0.72 - band * 0.19) + band * 1.94;
        let spectrum = pulse_band(0.5 - 0.5 * cos(a));
        let orbit = base + band * 0.053 + 0.019 * cos(2.0 * a)
            + (0.012 + 0.020 * energy) * spectrum;
        let gate = 0.34 + 0.66 * smoothstep(-0.9, 0.7, cos(a));
        let tint = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, band * 0.37);
        light += gate * pulse_stroke(abs(radius - orbit), 0.0024 - band * 0.00035, tint, 0.15);
    }
    return light;
}

