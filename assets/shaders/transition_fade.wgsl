fn tx_fade(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let wash = mix(globals.palette_background.rgb, globals.palette_accent.rgb, 0.5 + 0.5 * n.y);
    return mix(sample_scene(uv), wash, pow(a, 0.55 + f * 0.05));
}
