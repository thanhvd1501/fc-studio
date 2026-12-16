// Scene pass. All timing comes from the playhead and the deterministic pulse,
// so seeking, preview and export produce the same layers.
fn stage_aspect() -> f32 {
    return select(globals.aspect_ratio, params.effects.w, params.effects.w > 0.0);
}

fn stage_coords(p: vec2<f32>) -> vec2<f32> {
    return p * vec2<f32>(stage_aspect() / globals.aspect_ratio, 1.0);
}

// Keep both independent beams and the new spectrum clear of an active photo.
// Match center_image's 58% tile and the actual output aspect, not file metadata.
fn tile_clearance(center: vec2<f32>) -> f32 {
    let shape = params.effects.z;
    if shape == 0.0 {return 1.0;}
    let p = abs(stage_coords(center)) / min(1.0, stage_aspect());
    let rounding = select(0.0, 0.29 * 0.23, shape == 2.0);
    let q = p - (0.29 - rounding);
    let box_sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rounding;
    return smoothstep(0.0, 0.014, select(box_sd, length(p) - 0.29, shape == 3.0));
}

// Geometric antialiasing in screen pixels, including when rendering a thumbnail.
fn neon_line(d: f32, width: f32, pixel: f32) -> f32 {
    let half_px = 0.65 * pixel;
    return 1.0 - smoothstep(max(0.0, width - half_px), width + half_px, abs(d));
}

fn neon_trace(d: f32, width: f32, pixel: f32) -> f32 {
    return neon_line(d, width, pixel) + 0.23 * exp(-abs(d) / (4.5 * width));
}

fn neon_tint(x: f32) -> vec3<f32> {
    let left = globals.palette_primary.rgb;
    let right = globals.palette_accent.rgb;
    let bridge = mix(globals.palette_secondary.rgb, vec3<f32>(1.0), 0.22);
    return mix(mix(left, bridge, smoothstep(-0.21, 0.015, x)),
               right, smoothstep(-0.02, 0.21, x));
}

fn neon_ring(point: vec2<f32>, hud: bool) -> vec3<f32> {
    let p = stage_coords(point) / min(1.0, stage_aspect());
    let pixel = max(fwidth(p.y), 0.0001);
    let r = length(p);
    let energy = pulse_energy();
    let t = globals.time_ms * 0.001;
    let tile = params.effects.z;
    let root = select(0.212, select(0.406, 0.351, tile == 3.0), tile != 0.0)
        + select(0.022, 0.010, tile != 0.0) * energy;
    let d = r - root;
    if r < 0.070 || abs(d) > 0.195 {return vec3<f32>(0.0);}

    let phi = atan2(p.y, p.x);
    let count = params.options.y;
    let sector = phi * (count / PULSE_TAU);
    let bar = round(sector);
    let bin_angle = bar * (PULSE_TAU / count);
    let band = pulse_band(0.5 - 0.5 * cos(bin_angle));
    let tint = neon_tint(p.x * (0.22 / root));
    let ice = mix(tint, vec3<f32>(1.0), 0.38);
    // Eight clusters, not eight identical fans. Neighbouring pins sample
    // different audio bins; varied attacks are strongest near each crest.
    let crest = max(0.0, 1.0 - 2.7 * abs(fract(bin_angle * 8.0 / PULSE_TAU + 0.5) - 0.5));
    let accent = 0.84 + 0.15 * sin(3.0 * bin_angle - 1.4 * t)
        + 0.11 * cos(bar * 2.38) + 0.14 * band;
    let room = select(1.0, 0.52, tile != 0.0);
    let height = room * (0.004 + 0.018 * band
        + crest * crest * (0.072 + 0.050 * energy + 0.027 * band) * accent);
    let axial = max(d, -1.20 * d);
    let across = abs(sector - bar) * r * PULSE_TAU / count;
    let taper = 1.0 - smoothstep(0.0, height, axial);
    let pin = neon_line(across, 0.00039 + 0.00112 * taper, pixel)
        * (1.0 - smoothstep(height - pixel, height + pixel, axial));
    let rim = neon_trace(d, 0.00187, pixel);
    let inner = d + room * 0.078;
    var color = ice * rim + tint * (0.15 + energy * 0.08) * exp(-abs(d) * 82.0);

    if !hud {
        color += mix(tint, ice, 0.47) * (0.85 * pin + 0.14 * taper * exp(-across * 330.0));
        color += 0.52 * tint * neon_trace(inner, 0.00087, pixel);
        let tick = neon_line(fract(sector + 0.5) - 0.5, 0.135, pixel * count / (r * PULSE_TAU));
        let dots = neon_line(fract(inner / 0.009 + 0.5) - 0.5, 0.105, pixel / 0.009);
        color += tint * 0.37 * tick * dots * smoothstep(0.004, 0.016, inner)
            * (1.0 - smoothstep(0.034, 0.047, inner));
        // Three fine orbital filaments bridge the gaps between the fans.
        for (var i = 0; i < 3; i += 1) {
            let k = f32(i);
            let wing = pow(0.5 - 0.5 * cos(8.0 * phi + 0.13 * sin(t)), 4.0);
            let orbit = (-0.024 + (0.031 + 0.006 * k + 0.009 * energy) * wing) * room;
            color += tint * (0.24 + 0.09 * k) * neon_line(d - orbit, 0.00066, pixel);
        }
    } else {
        let dots = neon_line(fract(d / 0.0056 + 0.5) - 0.5, 0.235, pixel / 0.0056);
        color += ice * pin * (0.27 + 0.73 * dots);
        let edge = 1.0 - abs(sin(4.0 * phi + 0.08 * sin(0.9 * t)));
        let star = edge * edge * (0.039 + 0.023 * energy);
        color += tint * neon_trace(d - (star - 0.026) * room, 0.00138, pixel);
        color += 0.69 * ice * neon_trace(d - (-star - 0.026) * room, 0.00107, pixel);
        // Two counter-rotating, interrupted instrument scales.
        let arc = smoothstep(-0.03, 0.08, cos(8.0 * phi - t * 0.68));
        let dial = smoothstep(-0.29, -0.17, cos(4.0 * phi + t * 0.83));
        color += tint * arc * neon_trace(d - 0.045 * room, 0.00142, pixel);
        color += ice * dial * neon_trace(inner, 0.00112, pixel);
        color += 0.36 * tint * neon_line(abs(inner + 0.006) - 0.0022, 0.00066, pixel);
    }
    return color;
}

// Two sparse bundles: one along the lower horizon and one behind the outer
// edges of the HUD. Staggered phases keep the strands weaving instead of
// translating a single sine curve up and down.
fn prism_ribbons(point: vec2<f32>) -> vec3<f32> {
    let p = stage_coords(point);
    let x = p.x / stage_aspect();
    let pixel = max(fwidth(p.y), 0.0001);
    let top = p.y < 0.0;
    let y = p.y - select(0.324, -0.155, top);
    if abs(y) > 0.135 {return vec3<f32>(0.0);}
    let t = globals.time_ms * 0.001;
    let energy = pulse_energy();
    let freq = pulse_band(0.5 + 0.44 * sin(t * 0.36));
    let phase = 31.0 * x + t * select(-1.48, 1.04, top);
    let envelope = (0.027 + 0.045 * energy + 0.022 * freq) * (0.79 + 0.21 * sin(x * 18.0 - t));
    var strength = 0.0;
    for (var strand = 0; strand < 8; strand += 1) {
        let k = f32(strand) / 7.0;
        let wave = sin(phase + 2.63 * k) + 0.38 * sin(phase * 1.54 - 1.72 * k + 0.91 * t);
        let distance = y - envelope * wave - (k - 0.5) * 0.018;
        strength += (0.21 + 0.40 * k * k) * neon_trace(distance, 0.00047 + 0.00043 * k, pixel);
    }
    let amber = vec3<f32>(1.0, 0.53, 0.19);
    let tint = mix(neon_tint(x), amber, 0.67 * exp(-230.0 * (x - 0.245) * (x - 0.245)));
    let gate = select(1.0, 0.50 * smoothstep(0.20, 0.36, length(p)), top);
    return tint * min(strength, 1.6) * gate;
}

// Bilateral fans with fixed emitters and playhead-driven steering. Distance
// is measured perpendicular to each ray, so oblique rays remain hair-thin.
fn stage_lights(center: vec2<f32>) -> vec3<f32> {
    let p = stage_coords(center);
    let aspect = stage_aspect();
    let pixel = max(fwidth(p.y), 0.0001);
    if p.y > 0.18 {return vec3<f32>(0.0);}
    let time = globals.time_ms * 0.001;
    let pulse = pulse_energy();
    var color = vec3<f32>(0.0);
    for (var side = 0; side < 2; side += 1) {
        let sign_x = select(1.0, -1.0, side == 1);
        let side_tint = select(globals.palette_primary.rgb, globals.palette_accent.rgb, side == 1);
        for (var bank = 0; bank < 2; bank += 1) {
            let outer = bank == 0;
            let origin = vec2<f32>(select(-0.226, -0.396, outer) * aspect, select(0.028, 0.084, outer));
            let q = vec2<f32>(sign_x * p.x, p.y) - origin;
            let source = length(q);
            let hue = select(globals.palette_secondary.rgb, side_tint, outer);
            color += hue * (0.76 * exp(-source * 110.0) + 0.22 * exp(-source * 34.0))
                + vec3<f32>(1.42 * exp(-source * 310.0));
            let n = select(3, 5, outer);
            for (var i = 0; i < n; i += 1) {
                let k = f32(i);
                let sweep = 0.078 * sin(time * (0.42 + 0.064 * k) + 1.27 * k + 0.48 * sign_x + f32(bank));
                let dx = select(-0.116 + k * 0.275, 0.095 + k * 0.236, outer) + sweep;
                let dir = normalize(vec2<f32>(dx * aspect, -0.57));
                let along = dot(q, dir);
                let dist = abs(q.x * dir.y - q.y * dir.x);
                let fade = smoothstep(-pixel, pixel, along) * exp(-max(along, 0.0) * 1.23);
                var tint = select(hue, globals.palette_secondary.rgb, i == 1 || i == 4);
                if outer && i == 3 {tint = vec3<f32>(1.0, 0.48, 0.16);}
                let ray = neon_trace(dist, select(0.00068, 0.00098, outer), pixel);
                color += tint * fade * ray * select(0.52, 0.89, outer);
            }
        }
    }
    let aperture = smoothstep(0.12, 0.29, length(p) / min(1.0, aspect));
    return color * aperture * (0.63 + 0.26 * pulse);
}
