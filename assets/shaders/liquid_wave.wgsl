fn liquid_wave(p: vec2<f32>) -> vec3<f32> {
    let u = 0.5 + p.x / globals.aspect_ratio;
    let pulse = pulse_energy();
    let far = p.y - 0.185 + 0.19 * spectral_curve(u) + 0.024 * pulse;
    let near = p.y - 0.24 + 0.13 * spectral_curve(1.0 - u) + 0.072 * pulse_band(u) + 0.05 * pulse;
    return globals.palette_secondary.rgb * coverage(-far) * 0.45 + globals.palette_primary.rgb * coverage(-near) * 0.65 + exp(-abs(near) * 130.0) * globals.palette_accent.rgb;
}
