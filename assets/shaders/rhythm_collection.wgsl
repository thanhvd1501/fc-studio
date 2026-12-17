// The same music sample always yields the same silhouette, regardless of
// playhead time. The attack/release envelope accents the local FFT contours.
struct Rhythm {
    beat: f32,
    bins: f32,
    px: f32,
};

fn rhythm_band(u: f32) -> f32 {
    return pulse_band(u);
}

fn rhythm_glint(d: vec2<f32>, radius: f32, px: f32) -> f32 {
    let dist = length(d);
    return neon_line(dist, radius, px) + 0.49 * exp(-dist / (radius * 2.4));
}

// Radius is in units of the shortest side. Leave space for the center
// photo, compressing the decorative fringe on larger sleeves.
struct Halo {
    angle: f32,
    radius: f32,
    base: f32,
    room: f32,
    bin: f32,
    along: f32,
    signal: f32,
    tint: vec3<f32>,
};

fn halo_coords(p: vec2<f32>, b: Rhythm) -> Halo {
    let a = atan2(p.y, p.x);
    let r = length(p);
    let tile = tile_half_size();
    let box = params.effects.z == 1.0 || params.effects.z == 2.0;
    let edge = tile * select(1.0, 1.20, box);
    let base = max(0.181, edge + 0.022);
    let room = clamp((0.480 - base) / 0.260, 0.33, 1.0);
    let sector = a * (b.bins / PULSE_TAU);
    let bin = round(sector);
    let along = (sector - bin) * (r * PULSE_TAU / b.bins);
    let signal = rhythm_band(2.0 * abs(bin) / b.bins);
    let tint = neon_tint(p.x * 0.21 / base);
    return Halo(a, r, base + 0.023 * b.beat * room, room, bin, along, signal, tint);
}

// Twelve petal centers sample twelve different parts of the FFT. Interpolate
// around the circle, including the last-to-first join, rather than snapping
// the outline and its glow to the nearest petal's height.
fn lotus_petal_band(turn: f32) -> f32 {
    let petal = (turn + 0.5) * 12.0;
    let lower = floor(petal);
    let a = spectral_curve(fract((lower + 0.5) / 12.0));
    let b = spectral_curve(fract((lower + 1.5) / 12.0));
    return mix(a, b, smoothstep(0.0, 1.0, fract(petal)));
}

// Two interlocking corollas with luminous veins and unequal per-petal reach.
fn frost_lotus(h: Halo, b: Rhythm) -> vec3<f32> {
    let d = h.radius - h.base;
    let theta = h.angle;
    let crest = pow(0.5 + 0.5 * cos(12.0 * theta), 0.68);
    let band = lotus_petal_band(theta / PULSE_TAU);
    let length_a = (0.041 + 0.052 * b.beat + 0.148 * band) * h.room;
    // A folded axis has no jump at the ends. Keep the original spectrum
    // spacing away from the horizontal axis, easing only the endpoints.
    let folded = clamp(abs(theta) * 2.0 / PULSE_TAU, 0.0, 1.0);
    let edge_room = min(folded, 1.0 - folded);
    let ease = 1.0 - smoothstep(0.0, 0.085, edge_room);
    let back_band = spectral_curve(mix(folded, 0.5 - 0.5 * cos(theta), ease));
    let length_b = (0.030 + 0.035 * b.beat + 0.078 * back_band) * h.room;
    let leaf = crest * length_a;
    let rear = length_b * (1.0 - crest);
    let ice = mix(h.tint, vec3<f32>(1.0), 0.39);
    let edge = neon_trace((d - leaf) * 0.54, 0.00105, b.px);
    let filigree = neon_trace((d - leaf * 0.78) * 0.62, 0.00058, b.px);
    let frost = smoothstep(-b.px, b.px, d) * (1.0 - smoothstep(leaf, leaf + b.px, d));
    let vein = neon_line(h.along, 0.00072, b.px) * (0.07 + 0.53 * h.signal);
    let point = rhythm_glint(vec2<f32>(d - length_a, h.radius * sin(6.0 * theta) / 6.0), 0.003, b.px);
    return ice * (edge + 0.79 * point + 0.69 * neon_trace(d + 0.013, 0.00117, b.px))
        + h.tint * (0.50 * filigree + frost * (0.051 + vein))
        + globals.palette_secondary.rgb * neon_trace(d - rear, 0.0014, b.px);
}

// A backlit corona crossed by a tilted orbit. The planet acts as a VU meter.
fn eclipse_transit(p: vec2<f32>, h: Halo, b: Rhythm) -> vec3<f32> {
    let d = h.radius - h.base;
    let flank = 0.5 + 0.5 * cos(h.angle - 0.46 * beat_metrics().mid);
    let reach = h.room * (0.007 + h.signal * 0.157 + 0.047 * b.beat * flank);
    let tail = smoothstep(-0.005, 0.003, d) * (1.0 - smoothstep(0.0, reach, d));
    let ray = tail * neon_line(h.along, 0.00107, b.px);
    let disc = neon_trace(d, 0.0019 + 0.0025 * flank, b.px)
        + (0.08 + 0.30 * flank) * exp(-abs(d) / (0.021 + 0.013 * b.beat));
    let tilt = 0.31 + 0.09 * beat_metrics().bass;
    let axis = vec2<f32>(cos(tilt), -sin(tilt));
    let q = vec2<f32>(dot(axis, p), dot(vec2<f32>(-axis.y, axis.x), p));
    let orbit = h.base + h.room * (0.155 + 0.040 * b.beat);
    let path = (length(q * vec2<f32>(1.0, 3.9)) - orbit) * 0.32;
    let ring = neon_trace(path, 0.0012, b.px) + 0.34 * neon_line(path - 0.004, 0.0006, b.px);
    let phase = 1.4 * beat_metrics().rms + 0.29 * b.beat;
    let sun = rhythm_glint(q - orbit * vec2<f32>(cos(phase), sin(phase) / 3.9), 0.005, b.px);
    let depth = smoothstep(h.base * 0.76, h.base, h.radius);
    return mix(globals.palette_secondary.rgb, globals.palette_accent.rgb, flank) * (disc + 0.85 * ray)
        + globals.palette_primary.rgb * depth * (ring + 2.3 * sun);
}

// A faceted gate: pairs of stepped spectrum rails on the four diamond edges.
fn voltage_gate(p: vec2<f32>, h: Halo, b: Rhythm) -> vec3<f32> {
    let q = abs(p);
    let base = h.base + 0.023 * h.room;
    let d = (q.x + q.y) * 0.707107 - base;
    let lane = (q.x - q.y) * 0.707107;
    let pitch = 8.0 * base / b.bins;
    let tick = round(lane / pitch);
    let across = abs(lane - tick * pitch);
    let signal = rhythm_band(0.5 + tick * 4.0 / b.bins);
    let reach = h.room * (0.009 + 0.018 * b.beat + 0.101 * signal);
    let ramp = smoothstep(0.006, 0.012, d) * (1.0 - smoothstep(reach, reach + b.px, d));
    let bars = neon_line(across, pitch * 0.29, b.px) * ramp;
    let flare = exp(-abs(abs(lane) - base * (0.15 + 0.73 * b.beat)) * 23.0);
    let rail = neon_trace(d, 0.0021, b.px) * (0.6 + flare);
    let steps = neon_line(d - reach - 0.007, 0.0012, b.px) * neon_line(across, pitch * 0.31, b.px);
    let inner = neon_trace(d + h.room * 0.032, 0.00092, b.px) * smoothstep(0.02, 0.08, abs(lane));
    let hue = mix(globals.palette_secondary.rgb, globals.palette_primary.rgb, smoothstep(-base, base, lane));
    return hue * (rail + bars * (0.36 + signal * 0.40))
        + globals.palette_accent.rgb * (0.62 * inner + steps);
}

// An open, graduated dial with a pair of live meters and a traveling marker.
fn polar_compass(h: Halo, b: Rhythm) -> vec3<f32> {
    let d = h.radius - h.base;
    let arc = cos(h.angle - 1.5707963);
    let gate = 1.0 - smoothstep(0.765, 0.79, arc);
    let major = abs(h.bin - 6.0 * round(h.bin / 6.0)) < 0.5;
    let length_t = select(0.009, 0.028, major) * h.room;
    let tick = neon_line(h.along, select(0.00082, 0.00155, major), b.px)
        * neon_line(d - length_t * 0.5, length_t * 0.5, b.px);
    let radius = (0.043 + 0.157 * h.signal + 0.034 * b.beat) * h.room;
    let bar = neon_line(h.along, 0.00145, b.px) * smoothstep(0.032 * h.room, 0.041 * h.room, d)
        * (1.0 - smoothstep(radius - b.px, radius + b.px, d));
    let dot_grid = neon_line(fract(d / 0.008) - 0.5, 0.205, b.px / 0.008);
    let meter = 1.0 - smoothstep(-0.62 + 1.25 * b.beat, -0.60 + 1.25 * b.beat, arc);
    let sweep = pow(max(cos(h.angle + 2.8 * beat_metrics().rms), 0.0), 14.0);
    let scale = neon_trace(d - 0.032 * h.room, 0.0014, b.px);
    let bracket = neon_trace(d + 0.010, 0.0026, b.px) * (0.05 + 0.86 * meter);
    let crown = neon_trace(d - 0.047 * h.room, 0.0011, b.px) * smoothstep(0.85, 0.89, arc);
    return gate * (globals.palette_accent.rgb * (bracket + tick * 0.8)
        + h.tint * (bar * dot_grid + scale * (0.53 + 1.14 * sweep)))
        + h.tint * (0.80 * crown + 0.48 * neon_line(d + 0.024, 0.00095, b.px));
}

// Six spiral arms, each made of paired pearls rather than a filled disc.
fn violet_vortex(h: Halo, b: Rhythm) -> vec3<f32> {
    let d = h.radius - h.base;
    let u = 2.0 * abs(h.angle) / PULSE_TAU;
    let reach = (0.103 + 0.041 * b.beat + 0.092 * spectral_curve(u)) * h.room;
    let v = d / reach;
    let spiral = h.angle - 1.84 * v - 0.21 * beat_metrics().mid;
    let strand = sin(3.0 * spiral);
    let gate = smoothstep(-0.08, 0.17, v) * (1.0 - smoothstep(0.73, 1.06, v));
    let curl = d - (0.012 + 0.016 * b.beat) * h.room * cos(6.0 * h.angle);
    let thread = neon_trace(strand * 0.038, 0.00092, b.px);
    let lap = v * b.bins * 0.20;
    let local = (lap - round(lap)) * reach / (b.bins * 0.20);
    let bright = rhythm_glint(vec2<f32>(local, (strand - 0.32) * 0.037), 0.00145 + 0.0028 * h.signal, b.px);
    let opposite = neon_line(strand + 0.69, 0.028, b.px * 28.0);
    let tint = mix(globals.palette_secondary.rgb, globals.palette_accent.rgb, clamp(v, 0.0, 1.0));
    return tint * gate * (0.91 * thread + 0.31 * opposite + bright + 0.09 * exp(-abs(strand) * 2.6))
        + h.tint * (0.87 * neon_trace(curl, 0.00138, b.px) + 0.43 * neon_trace(d + 0.020, 0.00083, b.px));
}

// The linear arrangements use x as a fraction of frame width and y in
// frame-height units. Short edge fades keep the wave ends inside the safe area.
fn skyline_fm(p: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let u = p.x * b.bins;
    let col = round(u);
    let x = col / b.bins;
    let band = rhythm_band(abs(x) * 2.05);
    let tower = 0.003 + (0.263 + 0.049 * b.beat) * band;
    let y = select(-p.y, 2.4 * p.y, p.y > 0.0);
    let strength = select(1.0, 0.28 * exp(-y * 8.5), p.y > 0.0);
    let width = stage_aspect() / b.bins;
    let window = neon_line((u - col) * width, 0.326 * width, b.px);
    let row = neon_line(fract(y * 92.0) - 0.5, 0.325, b.px * 92.0);
    let fill = (1.0 - smoothstep(tower - b.px, tower + b.px, y)) * (0.14 + 0.70 * row);
    let cap = neon_trace(y - tower - 0.009 - 0.007 * b.beat, 0.00147, b.px);
    let color = mix(neon_tint(x), globals.palette_secondary.rgb, 0.62 * smoothstep(0.05, 0.25, y));
    return color * (strength * window * (fill + cap) + 0.52 * neon_trace(p.y, 0.00118, b.px));
}

// The low/mid ridges anchor the composition; fine detail moves with each
// note, unlike a single periodic wave translated across the whole screen.
fn dune_echo(p: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let left = 0.19 + p.x;
    let right = 0.22 - p.x;
    let rise = (0.022 + 0.055 * b.beat + 0.066 * beat_metrics().bass) * exp(-left * left * 70.0);
    let fall = (0.020 + 0.048 * b.beat + 0.074 * beat_metrics().mid) * exp(-right * right * 102.0);
    let note = spectral_curve(0.5 + p.x);
    let ripple = 0.046 * spectral_curve(0.5 - p.x);
    let phase = p.x * b.bins * 0.14;
    var color = vec3<f32>(0.0);
    for (var i = 0; i < 12; i += 1) {
        let u = f32(i) / 11.0;
        let fold = ripple * sin(phase + 3.82 * u) * (0.70 + 0.30 * sin(phase * 1.55 - u));
        let ridge = (rise + fall + 0.115 * note) * (1.0 - u * 0.79) + fold - 0.116 * u;
        let pale = mix(globals.palette_accent.rgb, globals.palette_primary.rgb, u);
        let hue = mix(pale, globals.palette_secondary.rgb, 0.4 + 0.35 * sin(phase * 0.54 + u));
        color += hue * (0.83 - 0.52 * u) * neon_trace(p.y + ridge, 0.0012 - 0.00065 * u, b.px);
    }
    return min(color, vec3<f32>(1.50));
}

// Descending chimes with free droplets and a soft tail below each note.
fn jade_cascade(p: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let count = b.bins * 0.5;
    let u = p.x * count;
    let col = round(u);
    let x = col / count;
    let band = rhythm_band(1.0 - abs(x) * 2.15);
    let width = stage_aspect() / count;
    let dx = (u - col) * width;
    let top = -0.051 + 0.031 * cos(x * 11.8);
    let y = p.y - top;
    let end = 0.023 + 0.247 * band + 0.033 * b.beat;
    let thread = neon_trace(dx, 0.00085, b.px) * smoothstep(0.0, 0.066, y)
        * (1.0 - smoothstep(end - b.px, end + b.px, y));
    let drop = rhythm_glint(vec2<f32>(dx, y - end), 0.0027 + 0.0027 * band, b.px);
    let after = rhythm_glint(vec2<f32>(dx, y - end - 0.086 * band), 0.0022, b.px);
    let hue = mix(globals.palette_primary.rgb, globals.palette_secondary.rgb, 0.46 - 0.40 * cos(col * 0.16));
    return hue * (thread * 0.49 + after * band) + mix(hue, globals.palette_text.rgb, 0.5) * drop;
}

// Opposing frequency axes deform the two braided strands independently.
fn tidal_helix(p: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let phase = p.x * 22.4;
    let h = 0.014 + 0.040 * b.beat;
    let bend = 0.032 * cos(phase * 0.44) * beat_metrics().mid;
    let y = p.y - bend;
    let first = sin(phase) * (h + 0.136 * spectral_curve(0.5 + p.x));
    let second = -sin(phase + 0.51 * cos(phase * 0.65)) * (h + 0.136 * spectral_curve(0.5 - p.x));
    let bin = round(p.x * b.bins);
    let strength = rhythm_band(abs(bin) * 2.0 / b.bins);
    let dx = (p.x - bin / b.bins) * stage_aspect();
    let span = abs(first - second) * 0.5;
    let gap = y - 0.5 * (first + second);
    let stem = neon_line(gap, span, b.px) * neon_line(dx, 0.00092, b.px);
    let crest = select(second, first, cos(phase) > 0.0);
    let sparkle = rhythm_glint(vec2<f32>(dx, y - crest), 0.0018 + 0.0027 * strength, b.px);
    let shade = 0.70 + 0.30 * cos(phase);
    let blue = globals.palette_primary.rgb;
    let green = globals.palette_accent.rgb;
    return blue * (shade * neon_trace((y - first) * 0.61, 0.00158, b.px)
                   + 0.27 * neon_trace(y - first * 0.82, 0.00087, b.px))
        + green * ((1.4 - shade) * neon_trace((y - second) * 0.63, 0.00160, b.px) + sparkle * 0.68)
        + mix(blue, green, 0.42) * stem * (0.14 + 0.38 * strength);
}

// Opposing acoustic portals. Side-specific bands and elliptical delay rings
// send packets of energy towards the middle without covering the title.
fn stereo_drift(p: vec2<f32>, b: Rhythm) -> vec3<f32> {
    let side = p.x > 0.0;
    let v = abs(p.x);
    let local = (v - 0.293) * stage_aspect();
    let q = vec2<f32>(local * 2.52, p.y);
    let radius = length(q);
    let tint = select(globals.palette_primary.rgb, globals.palette_accent.rgb, side);
    let band = select(beat_metrics().bass, beat_metrics().mid, side);
    let base = 0.108 + 0.074 * b.beat + 0.045 * band;
    let angle = atan2(q.y, q.x);
    let sector = (angle / PULSE_TAU) * b.bins;
    let note = rhythm_band(0.5 - 0.5 * cos(round(sector) * PULSE_TAU / b.bins));
    let bar = neon_line((sector - round(sector)) * PULSE_TAU * radius / b.bins, 0.0011, b.px)
        * neon_line(radius - base, 0.009 + 0.055 * note, b.px);
    let rim = neon_trace((radius - base) * 0.55, 0.0018, b.px);
    var echo = 0.0;
    for (var i = 0; i < 5; i += 1) {
        let u = (0.5 + f32(i)) * 0.2;
        let r = length(vec2<f32>((local - 0.28 * u) * 2.7, p.y));
        let target_r = base * (1.0 - 0.88 * u);
        echo += (1.0 - u) * smoothstep(0.0, 0.12, u) * neon_trace((r - target_r) * 0.5, 0.00088, b.px);
    }
    let voice = spectral_curve(select(v * 2.0, 1.0 - v * 2.0, side));
    let pulse = sin(local * 45.0) * (0.092 * voice + 0.029 * b.beat) * exp(-abs(local) * 4.1);
    let filament = neon_trace(p.y - pulse, 0.00148, b.px) * smoothstep(0.07, 0.22, v);
    return tint * (0.79 * rim + echo + bar * 0.63 + 0.72 * filament)
        + globals.palette_text.rgb * 0.30 * neon_trace(radius - base * 0.80, 0.00116, b.px);
}

fn rhythm_scene(point: vec2<f32>, style: u32) -> vec3<f32> {
    let p = stage_coords(point);
    let aspect = stage_aspect();
    let px = max(fwidth(p.y), 0.0001);
    let lane = vec2<f32>(p.x / aspect, p.y);
    let b = Rhythm(pulse_energy(), params.options.y, px);
    let fade = 1.0 - smoothstep(0.395, 0.485, abs(lane.x));
    switch style {
        case 13u: {return skyline_fm(lane, b) * fade;}
        case 14u: {return dune_echo(lane, b) * fade;}
        case 16u: {return jade_cascade(lane, b) * fade;}
        case 17u: {return tidal_helix(lane, b) * fade;}
        case 19u: {return stereo_drift(lane, b) * fade;}
        default: {}
    }

    let unit = min(1.0, aspect);
    let q = p / unit;
    if length(q) < 0.065 || length(q) > 0.86 {return vec3<f32>(0.0);}
    let polar = Rhythm(b.beat, b.bins, px / unit);
    let halo = halo_coords(q, polar);
    switch style {
        case 12u: {return frost_lotus(halo, polar);}
        case 15u: {return eclipse_transit(q, halo, polar);}
        case 18u: {return voltage_gate(q, halo, polar);}
        case 20u: {return polar_compass(halo, polar);}
        case 21u: {return violet_vortex(halo, polar);}
        default: {return vec3<f32>(0.0);}
    }
}
