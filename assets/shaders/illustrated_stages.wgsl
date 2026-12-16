// Five illustrated stages. The matched plates contain landscapes only;
// every meter, portal, ripple, sweeping beam and filament is drawn here.
// p is measured in frame-height units. Never use elapsed wall-clock time.
fn scenic_color(ink: vec3<f32>, mood: vec3<f32>) -> vec3<f32> {
    return mix(ink, mood, 0.32);
}

fn scenic_ribbon(y: f32, phase: f32, amp: f32, px: f32) -> f32 {
    var stroke = 0.0;
    if abs(y) < 2.0 * amp + 0.014 {
        for (var i = 0; i < 6; i++) {
            let k = f32(i) * 0.2;
            let path = sin(phase + k * 2.8) + 0.34 * sin(phase * 1.71 - 2.2 * k);
            let d = y - amp * path - (k - 0.5) * 0.012;
            stroke += (0.28 + 0.22 * k) * neon_trace(d, 0.00053 + 0.00047 * k, px);
        }
    }
    return min(stroke, 1.42);
}

// Elliptical wavefront with audio highlights, an inner scale and a
// discontinuous outer rim. Stretch correction keeps the rim line weight even.
fn scenic_portal(p: vec2<f32>, r: f32, squeeze: f32, b: Rhythm) -> f32 {
    let q = p * vec2<f32>(squeeze, 1.0);
    let radius = length(q);
    if radius < r * 0.54 || radius > r * 1.43 {return 0.0;}
    let dir = q / radius;
    let metric = 1.0 / length(dir * vec2<f32>(squeeze, 1.0));
    let theta = atan2(q.y, q.x);
    let edge = neon_trace((radius - r) * metric, 0.0015, b.px);
    let inside = neon_line((radius - 0.84 * r) * metric, 0.00091, b.px);
    let outer = neon_trace((radius - 1.12 * r) * metric, 0.00097, b.px);
    let gate = smoothstep(-0.18, 0.14, cos(3.0 * theta - 0.81 * b.beat));
    let flare = pow(max(0.0, cos(theta * 2.0 + beat_metrics().mid)), 7.0);
    let tick = neon_line(sin(theta * floor(b.bins * 0.36)), 0.31, min(0.35, b.px * 90.0));
    return edge * (0.74 + flare) + outer * gate * 0.82 + inside * (0.33 + 0.56 * tick);
}

// Narrow shafts leading from landscape features. The color and spread of
// adjacent rays differ; bass widens the fan rather than washing out the frame.
fn scenic_fan(q: vec2<f32>, count: i32, tilt: f32, spread: f32, hue: vec3<f32>, b: Rhythm) -> vec3<f32> {
    if q.y > 0.035 {return vec3<f32>(0.0);}
    let source = length(q);
    var result = hue * (0.76 * exp(-source * 94.0) + 0.11 * exp(-source * 24.0))
        + vec3<f32>(1.8 * exp(-source * 235.0));
    for (var i = 0; i < count; i++) {
        let k = f32(i) / f32(count - 1);
        let steer = 0.083 * sin(0.00067 * globals.time_ms + 4.6 * k + tilt);
        let a = tilt + steer + spread * (k - 0.5) * (0.93 + 0.14 * b.beat);
        let d = q.x * cos(a) + q.y * sin(a);
        let tint = mix(hue, globals.palette_secondary.rgb, 0.36 * k);
        let ray = neon_trace(d, 0.00087 + 0.00044 * b.beat, b.px);
        result += tint * (0.38 + 0.38 * b.beat) * ray * exp(-source * 2.1) * smoothstep(-0.001, 0.004, -q.y);
    }
    return result;
}

// Retro sunset: a cropped radial crown above the horizon, stepped meters on
// both shoulders and two ribbons following the road into the vanishing point.
fn synthwave_highway(p: vec2<f32>, uv: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let cyan = scenic_color(vec3<f32>(0.037, 0.78, 1.0), globals.palette_primary.rgb);
    let pink = scenic_color(vec3<f32>(1.0, 0.077, 0.62), globals.palette_accent.rgb);
    // A shallow bevel on the upper arc tucks the halo between the sun and
    // the top of the frame without moving the equatorial spikes off-center.
    let headroom = smoothstep(0.023, 0.143, uv.y);
    let q = vec2<f32>(p.x, (p.y + 0.246) * (1.12 - 0.12 * headroom));
    let radius = length(q);
    let r = 0.258 + 0.008 * b.beat;
    let edge = radius - r;
    var color = vec3<f32>(0.0);
    if abs(edge) < 0.143 && uv.y < 0.602 {
        let angle = atan2(q.y, q.x);
        let index = angle * b.bins / PULSE_TAU;
        let idx = round(index);
        let bin = idx * PULSE_TAU / b.bins;
        let band = rhythm_band(0.5 + 0.48 * sin(bin * 2.0 + 0.4));
        let reach = 0.003 + 0.027 * band + (0.041 * b.beat + 0.065 * band)
            * pow(abs(cos(3.0 * bin)), 14.0);
        let pin = neon_line((index - idx) * r * PULSE_TAU / b.bins, 0.00126, b.px)
            * neon_line(edge - 0.02, reach, b.px);
        let hue = mix(pink, cyan, smoothstep(-0.095, 0.095, q.x));
        let tick = neon_line(edge - 0.047, 0.00112, b.px) * neon_line(index - idx, 0.18, b.px / 0.012);
        color += (cyan * neon_trace(edge, 0.00253, b.px) + headroom * (
            pink * neon_trace(edge - 0.019, 0.00142, b.px) + hue * (pin * 0.90 + 0.59 * tick)))
            * (1.0 - smoothstep(0.442, 0.543, uv.y));
    }
    let x = abs(uv.x - 0.5);
    let col = (x - 0.207) * b.bins * 0.31;
    let cell = floor(col);
    if col > 0.0 && x < 0.482 && uv.y < 0.466 {
        let y = 0.466 - uv.y;
        let u = (cell + 0.5) / (b.bins * 0.31 * 0.275);
        let band = rhythm_band(u);
        let h = 0.015 + (0.212 + 0.054 * b.beat) * band;
        let windows = neon_line(fract(col) - 0.5, 0.375, b.px * 23.0)
            * neon_line(fract(y * 85.0) - 0.5, 0.320, b.px * 85.0);
        let gate = (1.0 - smoothstep(h - b.px, h + b.px, y)) * smoothstep(0.004, 0.055, y);
        color += mix(cyan, pink, smoothstep(0.04, 0.22, y)) * windows * gate * 0.84;
    }
    if uv.y > 0.633 {
        let u = (uv.y - 0.633) / 0.367;
        let curve = 0.481 + 0.113 * sin(4.65 * u - 0.36) - 0.025 * u * u;
        let lane = (uv.x - curve) * stage_aspect();
        let amp = (0.018 * b.beat + 0.040 * spectral_curve(u)) * u;
        let wave = scenic_ribbon(abs(lane) - 0.43 * u, 22.0 * u + sign(lane), amp, 1.85 * b.px);
        color += mix(cyan, pink, 0.5 + 0.45 * sin(9.0 * u + sign(lane))) * wave * smoothstep(0.0, 0.37, u) * 0.79;
    }
    if params.options.w > 0.0 {
        color += 0.8 * scenic_fan(vec2<f32>(abs(p.x) - 0.215 * stage_aspect(), uv.y - 0.387), 3, 0.79, 0.47, vec3<f32>(1.0, 0.54, 0.16), b);
    }
    return color;
}

fn scenic_square(q: vec2<f32>, angle: f32, r: f32, px: f32) -> f32 {
    let dir = vec2<f32>(cos(angle), sin(angle));
    let v = abs(vec2<f32>(dot(q, dir), dot(q, vec2<f32>(-dir.y, dir.x))));
    return neon_trace(max(v.x, v.y) - r, 0.00083, px);
}

// An eight-point crystal seal reflected in the lagoon.
fn crystal_forest(p: vec2<f32>, uv: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let aspect = stage_aspect();
    let q = p - vec2<f32>(0.199 * aspect, -0.065);
    let mint = scenic_color(vec3<f32>(0.035, 0.99, 0.76), globals.palette_primary.rgb);
    let violet = scenic_color(vec3<f32>(0.77, 0.18, 1.0), globals.palette_secondary.rgb);
    let gold = scenic_color(vec3<f32>(1.0, 0.53, 0.16), globals.palette_accent.rgb);
    let hue = mix(violet, mint, smoothstep(-0.23, 0.16, q.x));
    let radius = length(q);
    let r = 0.174 + 0.016 * b.beat;
    var color = vec3<f32>(0.0);
    if radius < 0.332 {
        let a = atan2(q.y, q.x);
        let index = a * b.bins / PULSE_TAU;
        let bin = round(index);
        let theta = bin * PULSE_TAU / b.bins;
        let signal = rhythm_band(0.5 - 0.5 * cos(theta));
        let crest = pow(abs(cos(5.0 * theta)), 9.0);
        let reach = 0.004 + 0.048 * signal + crest * (0.036 * b.beat + 0.042 * signal);
        let across = (index - bin) * PULSE_TAU * r / b.bins;
        let bar = neon_line(across, 0.00160, b.px) * neon_line(radius - r - 0.010, reach, b.px);
        color += hue * (neon_trace(radius - r, 0.00149, b.px) + bar * 0.89);
        color += mint * neon_trace(radius - r * 0.72, 0.00091, b.px);
        for (var i = 0; i < 3; i++) {
            let k = f32(i);
            let span = r * (0.522 - k * 0.133);
            let angle = sin(b.beat * 0.55 + k * 1.6) * 0.44;
            let star = scenic_square(q, angle, span, b.px) + scenic_square(q, angle + 0.785398, span, b.px);
            color += mix(hue, mint, k * 0.42) * 0.78 * star;
        }
    }
    let side = vec2<f32>(abs(q.x) - 0.268, q.y);
    color += mix(mint, gold, smoothstep(-0.1, 0.29, q.x)) * (0.81 * scenic_portal(side, r * 0.46, 2.44, b)
        + 0.57 * scenic_portal(side - vec2<f32>(0.087, 0.0), r * 0.22, 2.38, b));
    if uv.y > 0.59 {
        let ripple = length(vec2<f32>(q.x, (uv.y - 0.682) * 8.7));
        let lapping = fract(b.beat * 0.46 + ripple * 7.9);
        color += hue * (0.65 * neon_trace(ripple - 0.23, 0.0026, b.px * 3.3)
            + 0.34 * neon_line(lapping - 0.5, 0.045, b.px * 27.0)) * (1.0 - smoothstep(0.18, 0.38, ripple));
        let flow = (uv.y - 0.67) * 3.0;
        let path = 0.48 + 0.091 * sin(3.82 * flow) - 0.2 * flow;
        let ribbon = scenic_ribbon(uv.x - path, 15.5 * flow, 0.007 * b.beat + 0.028 * spectral_curve(flow), b.px);
        color += mix(mint, gold, 0.5 + 0.5 * sin(10.1 * flow)) * 0.72 * ribbon * smoothstep(0.0, 0.27, flow);
    }
    if params.options.w > 0.0 {
        color += 0.57 * scenic_fan(vec2<f32>(-abs(p.x) + 0.31 * aspect, uv.y - 0.269), 2, 1.12, 0.18, mint, b);
    }
    return color;
}

// Opposed packets. Each shoulder spans bass to treble; a static spatial
// profile frames the hottest bins without inventing periodic attacks.
fn scenic_packets(p: vec2<f32>, b: Rhythm, fire: bool) -> vec3<f32> {
    let x = abs(p.x) / stage_aspect();
    let bins = b.bins * select(1.94, 1.41, fire);
    let index = round(x * bins);
    let u = index / bins;
    let on_right = p.x > 0.0;
    let offset = select(0.075, 0.57, on_right);
    let freq = rhythm_band((u - 0.064) / 0.405);
    let phase = u * 17.8 + 0.19;
    let packet = pow(abs(cos(phase)), 6.0) + 0.38 * pow(abs(sin(phase * 1.76)), 6.0);
    let reach = 0.002 + 0.087 * freq + packet * (0.028 * b.beat + 0.083 * freq);
    let bin = neon_line((x * bins - index) * stage_aspect() / bins, 0.00131, b.px);
    let cap = 1.0 - smoothstep(reach - b.px, reach + b.px, abs(p.y));
    let body = bin * cap * (0.54 + 0.39 * exp(-abs(p.y) * 29.0));
    let edge = smoothstep(0.047, 0.123, x) * (1.0 - smoothstep(0.42, 0.50, x));
    let cold = scenic_color(vec3<f32>(0.056, 0.74, 1.0), globals.palette_primary.rgb);
    let red = scenic_color(vec3<f32>(1.0, 0.11, 0.075), globals.palette_accent.rgb);
    let orange = scenic_color(vec3<f32>(1.0, 0.23, 0.019), globals.palette_primary.rgb);
    let purple = scenic_color(vec3<f32>(0.80, 0.079, 1.0), globals.palette_secondary.rgb);
    let hue = select(select(cold, red, on_right), mix(purple, orange, smoothstep(0.05, 0.24, x)), fire);
    var color = hue * (body + 0.44 * neon_trace(p.y, 0.00129, b.px)) * edge;
    if fire {
        let local = abs(p.x) - 0.226 * stage_aspect();
        let r = 0.072 + 0.024 * b.beat + 0.019 * rhythm_band(offset);
        let oval = scenic_portal(vec2<f32>(local, p.y + local * 0.36), r, 1.75, b);
        let echo = scenic_portal(vec2<f32>(local - 0.06, p.y), r * 0.78, 2.55, b);
        let core = scenic_portal(vec2<f32>(local + 0.158, p.y), r * 0.47, 2.15, b);
        color += mix(orange, globals.palette_text.rgb, 0.23) * (1.04 * oval + 0.66 * echo) + purple * 0.78 * core;
        if params.options.w > 0.0 && p.y < -0.108 {
            // Aim independently: the summits differ in height, and each
            // beam must continue to the other side without a center seam.
            for (var i = 0; i < 2; i++) {
                let anchor = select(vec2<f32>(0.306, -0.142), vec2<f32>(0.263, -0.205), i == 1);
                let q = vec2<f32>(select(p.x, -p.x, i == 1) + anchor.x * stage_aspect(), p.y - anchor.y);
                color += scenic_fan(q, 7, 0.21, 1.99, orange, b);
                color += scenic_fan(q, 3, 0.13, 1.76, purple, b) * 0.68;
            }
        }
    } else {
        let q = p - vec2<f32>(0.144 * stage_aspect(), -0.218);
        let radius = length(q);
        if radius < 0.266 {
            let tilt = 0.185 * beat_metrics().mid;
            let d = vec2<f32>(q.x + tilt * q.y, q.y - tilt * q.x);
            let eq = vec2<f32>(d.x, d.y * 3.40);
            let r = 0.078 + 0.039 * b.beat;
            let theta = atan2(d.y, d.x);
            let pos = theta * b.bins / PULSE_TAU;
            let bin_a = round(pos) * PULSE_TAU / b.bins;
            let height = 0.002 + 0.028 * rhythm_band(0.5 + 0.5 * cos(bin_a)) * (0.62 + 0.38 * sin(bin_a * 7.0));
            let dots = neon_line(radius - r, height, b.px) * neon_line(pos - round(pos), 0.19, b.px * 138.0);
            let orbit = neon_trace((length(eq) - 1.31 * r) * 0.36, 0.00106, b.px);
            color += cold * (0.71 * dots + orbit + 0.31 * neon_line(radius - r, 0.00087, b.px));
        }
    }
    return color;
}

fn celestial_islands(p: vec2<f32>, uv: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let aspect = stage_aspect();
    let right = uv.x > 0.5;
    let origin = select(vec2<f32>(0.314, 0.344), vec2<f32>(0.718, 0.292), right);
    let q = (uv - origin) * vec2<f32>(aspect, 1.0);
    let gold = scenic_color(vec3<f32>(1.0, 0.65, 0.12), globals.palette_accent.rgb);
    let blue = scenic_color(vec3<f32>(0.028, 0.89, 1.0), globals.palette_primary.rgb);
    let ink = select(gold, blue, right);
    let r = select(0.147, 0.107, right) + 0.026 * b.beat;
    let dir = select(1.0, -1.0, right);
    let drift = dir * 0.019 * beat_metrics().mid;
    let local = vec2<f32>(q.x * dir, q.y + drift);
    let gate = scenic_portal(local, r, 1.35, b);
    let delay = scenic_portal(local - vec2<f32>(0.182, 0.0), 0.60 * r, 1.73, b);
    let orbit = length(local * vec2<f32>(1.0, 8.0)) - 1.52 * r;
    let glint = neon_trace(orbit * 0.19, 0.00078, b.px);
    let key = round(local.x * b.bins * 1.63);
    let amp = rhythm_band(abs(key) / (b.bins * 0.19));
    let reach = 0.013 + (0.218 * amp + b.beat * 0.063) * exp(-abs(local.x) * 19.0);
    let tower = neon_line(local.x - key / (b.bins * 1.63), 0.00090, b.px)
        * (1.0 - smoothstep(reach * 0.56, reach, abs(local.y))) * exp(-abs(local.x) * 31.0);
    let wave = scenic_ribbon(local.y, 19.0 * p.x, 0.018 * b.beat + 0.061 * spectral_curve(uv.x), b.px);
    let fade = smoothstep(0.016, 0.094, abs(uv.x - 0.5));
    return (ink * (1.63 * gate + 0.91 * tower + 0.72 * glint) + mix(blue, gold, 0.52) * delay
        + mix(blue, gold, 0.5 + 0.5 * sin(12.0 * p.x)) * wave * smoothstep(0.05, 0.18, abs(local.x))) * fade;
}

fn illustrated_stage(point: vec2<f32>, style: u32) -> vec3<f32> {
    let p = stage_coords(point);
    let uv = p / vec2<f32>(stage_aspect(), 1.0) + 0.5;
    let b = Rhythm(pulse_energy(), params.options.y, max(fwidth(p.y), 0.0001));
    switch style {
        case 22u: {return synthwave_highway(p, uv, b);}
        case 23u: {return crystal_forest(p, uv, b);}
        case 24u: {return scenic_packets(p, b, false);}
        case 25u: {return scenic_packets(p - vec2<f32>(0.0, 0.102), b, true);}
        default: {return celestial_islands(p, uv, b);}
    }
}
