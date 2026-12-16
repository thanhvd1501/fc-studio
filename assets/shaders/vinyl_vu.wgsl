fn vinyl_vu(p: vec2<f32>) -> vec3<f32> {
    let disc = p - vec2<f32>(-0.13, 0.0);
    let r = length(disc);
    let phase = atan2(disc.y, disc.x);
    let signal = pulse_band(0.5 - 0.5 * cos(phase));
    let pulse = pulse_energy();
    let sheen = pow(0.5 + 0.5 * cos(2.0 * phase), 7.0);
    let grooves = 0.14 + 0.08 * sin(r * 680.0) + 0.28 * sheen;
    let angle = mix(-2.7, -0.44, clamp(beat_metrics().rms * 1.5 + pulse * 0.28, 0.0, 1.0));
    let v = p - vec2<f32>(0.25, 0.09);
    let axis = vec2<f32>(cos(angle), sin(angle));
    let needle = length(v - axis * clamp(dot(v, axis), 0.0, 0.16));
    let ring = abs(r - 0.222 - 0.068 * signal - 0.012 * pulse);
    return coverage(r - 0.22) * grooves * globals.palette_secondary.rgb
        + coverage(r - 0.065) * globals.palette_primary.rgb
        + coverage(needle - 0.003) * globals.palette_accent.rgb
        + pulse_stroke(ring, 0.00155, globals.palette_primary.rgb, 0.16);
}
