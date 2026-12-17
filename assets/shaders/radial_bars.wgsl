fn radial_bars(p: vec2<f32>) -> vec3<f32> {
    let angle = fract(atan2(p.y, p.x) / PULSE_TAU + 0.5);
    let count = params.options.y;
    let bin = floor(angle * count);
    let turn = (bin + 0.5) / count;
    // Keep every frequency along the ring, but crossfade the two ends
    // locally so a high treble bin never cuts directly into a low bass bin.
    let join = 1.0 - smoothstep(0.0, 0.045, min(turn, 1.0 - turn));
    let pair = 0.5 * (pulse_band(turn) + pulse_band(1.0 - turn));
    let energy = mix(pulse_band(turn), pair, join);
    let radius = length(p);
    let pulse = pulse_energy();
    let root = 0.23 + 0.025 * pulse;
    let end = root + 0.005 + 0.224 * energy;
    let arc = (abs(fract(angle * count) - 0.5) - 0.34) * radius * PULSE_TAU / count;
    let bars = coverage(max(arc, max(root - radius, radius - end)));
    let halo = exp(-90.0 * abs(radius - root + 0.014)) * (0.3 + pulse);
    let tint = mix(turn, 0.5, join);
    return bars * mix(globals.palette_primary.rgb, globals.palette_accent.rgb, tint) + halo * globals.palette_glow.rgb;
}
