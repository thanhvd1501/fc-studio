fn dot_matrix_3d(p: vec2<f32>) -> vec3<f32> {
    let depth = max(p.y + 0.08, 0.018);
    let columns = params.options.y / 28.0;
    let lane = p.x * columns / depth;
    let energy = pulse_band(abs(floor(lane) + 0.5) / (0.38 * params.options.y));
    // Raise each column in perspective with its own frequency, not a conveyor belt.
    let grid = vec2<f32>(lane, 1.1 / depth - 0.78 * energy - 0.22 * pulse_energy());
    let d = length(fract(grid) - 0.5) - (0.064 + 0.29 * energy);
    return coverage(d) * smoothstep(0.02, 0.16, depth) * mix(globals.palette_secondary.rgb, globals.palette_glow.rgb, energy);
}
