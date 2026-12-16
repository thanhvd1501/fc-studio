fn silk_oscilloscope(p: vec2<f32>) -> vec3<f32> {
    var light = vec3<f32>(0.0);
    let band = spectrum_at(fract(p.x * 0.7 + 0.5));
    for (var i = 0; i < 7; i++) {
        let lag = f32(i) * 0.065;
        let t = globals.time_ms * 0.0017 - lag;
        let wave = sin(p.x * 9.0 + t) * (0.035 + band * 0.13) + sin(p.x * 17.0 - t) * 0.022;
        let d = abs(p.y - wave - lag * 0.09);
        let ink = coverage(d - 0.0025) + exp(-180.0 * d) * 0.35;
        light += mix(globals.palette_primary.rgb, globals.palette_accent.rgb, clamp(p.x + 0.5, 0.0, 1.0)) * ink * exp(-f32(i) * 0.48);
    }
    return light;
}
