fn liquid_wave(p: vec2<f32>) -> vec3<f32> {
    let t = globals.time_ms * 0.001;
    let energy = spectrum_at(clamp(p.x + 0.5, 0.0, 1.0));
    let swell = 0.18 - energy * 0.16;
    let far = p.y - swell + 0.052 * sin(7.0 * p.x + t);
    let near = p.y - swell - 0.055 + 0.04 * cos(11.0 * p.x - t * 1.4);
    return globals.palette_secondary.rgb * coverage(-far) * 0.45 + globals.palette_primary.rgb * coverage(-near) * 0.65 + exp(-abs(near) * 130.0) * globals.palette_accent.rgb;
}
