fn dot_matrix_3d(p: vec2<f32>) -> vec3<f32> {
    let depth = max(p.y + 0.08, 0.018);
    let grid = vec2<f32>(p.x, 0.22) / depth * 5.0 + vec2<f32>(0.0, globals.time_ms * 0.0004);
    let energy = spectrum_at(fract(abs(floor(grid.x)) / 32.0));
    let d = length(fract(grid) - 0.5) - (0.09 + 0.22 * energy);
    return coverage(d) * smoothstep(0.02, 0.16, depth) * mix(globals.palette_secondary.rgb, globals.palette_glow.rgb, energy);
}
