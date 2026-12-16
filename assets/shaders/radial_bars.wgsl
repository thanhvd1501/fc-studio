fn radial_bars(p: vec2<f32>) -> vec3<f32> {
    let angle = fract(atan2(p.y, p.x) / 6.283185 + 0.5);
    let count = params.options.y;
    let bin = floor(angle * count);
    let energy = pulse_band((bin + 0.5) / count);
    let radius = length(p);
    let pulse = pulse_energy();
    let root = 0.23 + 0.025 * pulse;
    let end = root + 0.005 + 0.224 * energy;
    let arc = (abs(fract(angle * count) - 0.5) - 0.34) * radius * 6.283185 / count;
    let bars = coverage(max(arc, max(root - radius, radius - end)));
    let halo = exp(-90.0 * abs(radius - root + 0.014)) * (0.3 + pulse);
    return bars * mix(globals.palette_primary.rgb, globals.palette_accent.rgb, angle) + halo * globals.palette_glow.rgb;
}
