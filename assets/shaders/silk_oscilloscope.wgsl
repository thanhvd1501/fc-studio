fn silk_oscilloscope(p: vec2<f32>) -> vec3<f32> {
    var light = vec3<f32>(0.0);
    let u = p.x / globals.aspect_ratio + 0.5;
    let voiced = spectral_curve(u);
    let accent = pulse_band(u);
    let bend = 0.045 * pulse_energy();
    let tint = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, clamp(u, 0.0, 1.0));
    for (var i = 0; i < 7; i++) {
        let lag = f32(i) / 6.0;
        let wave = (0.185 * voiced + 0.036 * accent + bend) * sin(15.0 * u - 1.1 * lag)
            + 0.058 * (accent - voiced) * (1.0 - lag);
        let d = abs(p.y - wave - lag * 0.027);
        let ink = coverage(d - 0.0025) + exp(-180.0 * d) * 0.35;
        light += tint * ink * exp(-f32(i) * 0.48);
    }
    return light;
}
