fn radial_bars(p: vec2<f32>) -> vec3<f32> {
    let angle = fract(atan2(p.y, p.x) / 6.283185 + 0.5);
    let count = params.options.y;
    let bin = floor(angle * count);
    let energy = spectrum_at((bin + 0.5) / count);
    let radius = length(p);
    let root = 0.23 + 0.025 * beat_metrics().bass;
    let end = root + 0.025 + 0.22 * energy;
    let arc = (abs(fract(angle * count) - 0.5) - 0.34) * radius * 6.283185 / count;
    let bars = coverage(max(arc, max(root - radius, radius - end)));
    let halo = exp(-90.0 * abs(radius - root + 0.014)) * (0.3 + beat_metrics().bass);
    return bars * mix(globals.palette_primary.rgb, globals.palette_accent.rgb, angle) + halo * globals.palette_glow.rgb;
}
