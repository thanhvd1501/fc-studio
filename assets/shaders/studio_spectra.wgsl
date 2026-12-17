// Studio spectra: all motion comes from the immutable FFT, band meters and
// seekable transient envelope, never from a free-running oscillator. Angles,
// column numbers and point positions are evaluated only for the current cell.
struct StudioAudio {
    sub: f32,
    bass: f32,
    body: f32,
    presence: f32,
    air: f32,
    hit: f32,
};

fn studio_audio() -> StudioAudio {
    let meters = beat_metrics();
    return StudioAudio(meters.sub_bass, meters.bass, params.color.z, params.color.w,
                       meters.high, pulse_energy());
}

fn studio_polar(q: vec2<f32>, style: u32, px: f32, a: StudioAudio) -> vec3<f32> {
    let r = length(q);
    if r < 0.10 || r > 0.59 { return vec3<f32>(0.0); }
    let angle = atan2(q.x, -q.y);
    let count = params.options.y;
    let sector = count * angle / PULSE_TAU;
    let index = round(sector);
    let pitch = r * PULSE_TAU / count;
    let across = (sector - index) * pitch;
    let base = max(0.204, tile_half_size() + 0.026);
    let room = clamp((0.46 - base) / 0.25, 0.25, 1.0);
    let d = r - base - room * (0.012 * a.sub + 0.018 * a.hit);
    let hue = neon_tint(q.x / base * 0.21);
    let pearl = mix(hue, globals.palette_text.rgb, 0.48);
    let local = pulse_band(abs(index) * 2.0 / count);
    let rim = neon_trace(d, 0.0018, px);
    if style == 27u {
        // Double ring of independent, radially quantised LED segments.
        let row = d / (0.014 * room);
        let level = 1.1 + 9.0 * local + 2.1 * a.hit + 1.6 * a.sub;
        let gate = smoothstep(0.25, 0.6, row) * (1.0 - smoothstep(level, level + 0.75, row));
        let led = neon_line(across, 0.353 * pitch, px)
            * neon_line(row - round(row), 0.34, px / (0.014 * room));
        let outside = neon_trace(d - 0.014 * room * (level + 1.1), 0.0018, px)
            * neon_line(across, 0.32 * pitch, px);
        let arc = smoothstep(-0.07, 0.09, sin(angle * 6.0 + a.bass * 1.4));
        let dial = neon_trace(d + 0.013, 0.0023, px) * arc;
        return hue * (led * gate * (0.39 + 0.55 * local) + 0.76 * dial)
             + pearl * (0.56 * rim + outside * (0.3 + 0.67 * a.hit));
    }
    if style == 28u {
        // Two interwoven contours meet smoothly at the frequency fold.
        let u = 0.5 - 0.5 * cos(angle);
        let energy = spectral_curve(u);
        let wave = sin(5.0 * angle + 1.8 * a.body - a.presence);
        let lift = (0.018 + 0.10 * energy + 0.045 * a.body) * room;
        let ribbon = d - lift * (1.05 + 0.87 * wave);
        let back = d - (0.013 + 0.071 * a.presence + 0.057 * energy) * (1.08 - wave) * room;
        let weave = neon_trace(ribbon * 0.62, 0.00145, px);
        let seam = neon_trace((ribbon + 0.012 * room) * 0.62, 0.0007, px);
        let stitch = neon_line(across, 0.001, px) * smoothstep(0.0, px, d)
                    * (1.0 - smoothstep(-px, px, ribbon));
        return hue * (0.55 * rim + 0.4 * seam + (0.08 + 0.30 * local) * stitch)
             + pearl * weave + globals.palette_secondary.rgb * neon_trace(back * 0.72, 0.0023, px);
    }
    // Nova Dust: assign three flecks to each frequency ray, staggered by
    // stable, per-ray depth. No particle history or random per-frame jitter.
    let seed = fract(abs(index) * 0.618034);
    let reach = room * (0.027 + 0.133 * local + 0.054 * a.hit + 0.03 * a.sub);
    let size = min(0.29 * pitch, 0.0022 + 0.0026 * local + 0.0009 * a.air);
    let near = rhythm_glint(vec2<f32>(across, d - reach * (0.14 + 0.36 * seed)), size, px);
    let far = rhythm_glint(vec2<f32>(across, d - reach * (0.64 + 0.35 * seed)), size * 0.72, px);
    let dust = rhythm_glint(vec2<f32>(across, d - reach * (1.17 - 0.20 * seed)), size * 0.55, px);
    return hue * (0.28 * rim + near * (0.5 + a.hit) + dust * (0.35 + a.air))
         + pearl * far * (0.72 + 0.5 * a.sub + 0.4 * local);
}

// Both column layouts anchor each cell to one frequency. A full-width base
// is never painted across the title: negative space is part of the meter.
fn studio_columns(p: vec2<f32>, style: u32, px: f32, a: StudioAudio) -> vec3<f32> {
    let aspect = stage_aspect();
    let count = round(params.options.y * select(0.26, 0.42, aspect >= 1.0));
    let x = p.x * count;
    let column = round(x);
    let cx = column / count;
    let dx = (x - column) * aspect / count;
    let width = 0.33 * aspect / count;
    let hue = neon_tint(cx);
    if style == 29u {
        let note = pulse_band(0.5 + cx * 1.11);
        let height = 0.007 + 0.28 * note + 0.044 * a.bass + 0.022 * a.hit;
        let y = 0.16 - p.y;
        let capsule = neon_line(length(vec2<f32>(dx, y - clamp(y, 0.0, height))), width, px);
        let cap = rhythm_glint(vec2<f32>(dx, y - height - width - 0.015 - 0.018 * a.hit),
                               width * 0.41, px);
        let sheen = smoothstep(0.0, height + width, y);
        return mix(globals.palette_secondary.rgb, hue, 0.28 + 0.72 * sheen)
               * capsule * (0.34 + 0.58 * sheen)
             + mix(hue, globals.palette_text.rgb, 0.24) * cap * (0.48 + 0.48 * a.air);
    }
    let level = pulse_band(abs(cx) * 2.20);
    let y = abs(p.y);
    let cell = (y - 0.014) / 0.013;
    let peak = 0.45 + 15.0 * level + 3.0 * a.presence + 1.4 * a.bass + a.hit;
    let gate = smoothstep(-0.75, -0.32, cell) * (1.0 - smoothstep(peak, peak + 0.41, cell));
    let step = neon_line(cell - round(cell), 0.337, px / 0.013);
    let rail = neon_line(dx, width, px);
    let tint = mix(hue, globals.palette_accent.rgb, smoothstep(0.05, 0.25, y));
    let reflection = select(1.0, 0.44, p.y > 0.0);
    return rail * (tint * reflection * step * gate
        + globals.palette_text.rgb * 0.47 * neon_trace(y, 0.0015 + a.hit * 0.001, px));
}

fn studio_trace(p: vec2<f32>, style: u32, px: f32, a: StudioAudio) -> vec3<f32> {
    let x = 0.5 + p.x * 1.11;
    let band = spectral_curve(x);
    let envelope = 1.0 - smoothstep(0.18, 0.47, abs(p.x));
    let hue = neon_tint(p.x);
    let silver = mix(globals.palette_text.rgb, hue, 0.47);
    if style == 31u {
        let lift = (0.041 + 0.08 * a.body + 0.08 * band) * envelope;
        let crest = sin(10.0 * p.x + 1.14 * a.presence + 0.48 * a.hit);
        let center = lift * crest + 0.034 * a.bass * envelope;
        let fold = (0.035 + 0.065 * a.body + 0.032 * a.hit) * cos(16.0 * p.x) * envelope;
        let ribbon = p.y - center;
        let soft = 1.0 - smoothstep(0.0, abs(fold) + px, abs(ribbon));
        var glowing = vec3<f32>(0.0);
        for (var i = -2; i <= 2; i += 1) {
            let f = 0.5 * f32(i);
            let tint = mix(hue, globals.palette_secondary.rgb, 0.45 + 0.45 * f);
            glowing += tint * (0.40 + 0.21 * abs(f)) * neon_trace((ribbon + f * fold) * 0.81, 0.0012, px);
        }
        return hue * soft * 0.074 + min(glowing, vec3<f32>(1.1));
    }
    // A stationary graticule and a pair of spectrally modulated traces.
    let phase = p.x * 32.0 + 1.38 * a.hit;
    let lift = (0.014 + 0.146 * band + 0.052 * a.presence) * envelope;
    let y = lift * sin(phase) + 0.021 * a.air * sin(phase * 3.0);
    let back = 0.65 * lift * cos(phase + a.body);
    let dots = vec2<f32>(fract(p.x * 32.0 + 0.5) - 0.5, fract(p.y * 24.0 + 0.5) - 0.5);
    let grid = neon_line(length(dots * vec2<f32>(stage_aspect() / 32.0, 1.0 / 24.0)), 0.0012, px)
        * (1.0 - smoothstep(0.16, 0.22, abs(p.y)));
    return silver * (0.15 * grid + 0.67 * neon_trace((p.y - y) * 0.63, 0.0014, px))
         + hue * (0.36 * neon_trace((p.y - y) * 0.72, 0.0038, px)
                + 0.77 * neon_trace((p.y - back) * 0.78, 0.0012, px));
}

// Offset rows of dots form a spectral fabric. A note lifts a whole column;
// the per-row offset stretches the mesh instead of flashing it on/off.
fn photon_mesh(p: vec2<f32>, px: f32, a: StudioAudio) -> vec3<f32> {
    let columns = round(params.options.y * min(1.0, stage_aspect()) * 0.54);
    let cell = p.x * columns;
    let col = round(cell);
    let v = col / columns;
    let band = pulse_band(0.5 + v * 1.1);
    let step_y = 0.013 + 0.005 * a.presence;
    let lift = (0.036 + 0.061 * a.hit) * sin(v * 12.5 + a.body) - 0.13 * band;
    let row = (p.y - lift) / step_y - 0.5 * fract(abs(col) * 0.5);
    let depth = abs(round(row)) / (3.0 + 5.0 * band + 1.6 * a.air);
    if depth > 1.2 { return vec3<f32>(0.0); }
    let delta = vec2<f32>((cell - col) * stage_aspect() / columns, (row - round(row)) * step_y);
    let size = (0.003 + 0.0022 * a.air + 0.0014 * band) * (1.0 - 0.53 * depth);
    let shine = rhythm_glint(delta, size, px) * (1.0 - smoothstep(0.2, 1.19, depth));
    return mix(neon_tint(v), globals.palette_secondary.rgb, clamp(depth, 0.0, 1.0)) * shine;
}

// Five horizontal readouts from low to high, with fixed dim channel marks
// and a bright end marker. The last marker carries the transient envelope.
fn studio_five(p: vec2<f32>, px: f32, a: StudioAudio) -> vec3<f32> {
    let slot = round(p.y / 0.063) + 2.0;
    if slot < 0.0 || slot > 4.0 { return vec3<f32>(0.0); }
    let row = p.y - (slot - 2.0) * 0.063;
    let u = (p.x + 0.335) / 0.67;
    let level = select(select(a.sub, a.bass, slot == 1.0),
                       select(select(a.body, a.presence, slot == 3.0), a.air, slot == 4.0),
                       slot >= 2.0);
    let tint = neon_tint((slot - 2.0) * 0.115);
    let steps = params.options.y * 0.40;
    let dx = px / (stage_aspect() * 0.67);
    let segment = neon_line(fract(u * steps) - 0.5, 0.355, dx * steps);
    let window = smoothstep(-dx, dx, u) * (1.0 - smoothstep(1.0 - dx, 1.0 + dx, u));
    let meter = segment * window * neon_line(row, 0.014, px);
    let lit = 1.0 - smoothstep(level - dx, level + dx, u);
    let peak = neon_trace(u - min(1.0, level + 0.015 + 0.037 * a.hit), 0.0019, dx)
        * neon_line(row, 0.021, px);
    let ticks = neon_line(fract(u * 10.0 + 0.50) - 0.50, 0.011, dx * 10.0)
        * neon_line(row - 0.023, 0.0028, px) * window;
    let lamp = rhythm_glint(vec2<f32>((p.x + 0.364) * stage_aspect(), row), 0.005, px);
    return tint * (meter * (0.066 + 0.85 * lit) + lamp * (0.47 + level) + 0.29 * ticks)
         + globals.palette_text.rgb * (0.38 + a.hit * 0.51) * peak;
}

fn quiet_wings(p: vec2<f32>, px: f32, a: StudioAudio) -> vec3<f32> {
    // Two fine vertical meters leave the middle clear even in 9:16.
    let aspect = stage_aspect();
    let edge = abs(p.x);
    if edge < 0.20 || edge > 0.45 { return vec3<f32>(0.0); }
    let steps = round(params.options.y * 0.55);
    let row = round(p.y * steps);
    let y = row / steps;
    let u = clamp(0.50 - y * 1.51, 0.0, 1.0);
    let band = pulse_band(select(u, 1.0 - u, p.x > 0.0));
    let gate = 1.0 - smoothstep(0.20, 0.34, abs(p.y));
    let x = (0.39 - edge) * aspect;
    let tint = select(globals.palette_primary.rgb, globals.palette_accent.rgb, p.x > 0.0);
    let bias = select(a.body, a.presence, p.x > 0.0);
    let reach = (0.008 + 0.098 * band + 0.04 * bias + 0.019 * a.hit) * aspect;
    let slat = neon_line(p.y - y, 0.0014, px) * neon_line(x - 0.5 * reach, 0.5 * reach, px);
    let tip = rhythm_glint(vec2<f32>(x - reach - 0.007, p.y - y), 0.0018 + 0.0012 * a.air, px);
    return gate * tint * (0.41 * neon_trace(x + 0.005, 0.0009, px)
            + 0.62 * slat + (0.33 + 0.63 * band) * tip);
}

fn studio_spectrum(point: vec2<f32>, style: u32) -> vec3<f32> {
    let coord = stage_coords(point);
    let aspect = stage_aspect();
    let px = max(fwidth(coord.y), 0.0001);
    let a = studio_audio();
    if style == 27u || style == 28u || style == 33u {
        let unit = min(aspect, 1.0);
        return studio_polar(coord / unit, style, px / unit, a);
    }
    let p = vec2<f32>(coord.x / aspect, coord.y);
    if abs(p.x) > 0.49 || abs(p.y) > 0.38 { return vec3<f32>(0.0); }
    let fade = 1.0 - smoothstep(0.398, 0.468, abs(p.x));
    switch style {
        case 29u, 30u: {return studio_columns(p, style, px, a) * fade;}
        case 31u, 32u: {return studio_trace(p, style, px, a) * fade;}
        case 34u: {return photon_mesh(p, px, a) * fade;}
        case 35u: {return studio_five(p, px, a);}
        case 36u: {return quiet_wings(p, px, a);}
        default: {return vec3<f32>(0.0);}
    }
}
