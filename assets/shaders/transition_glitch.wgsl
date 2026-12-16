fn tx_glitch(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let row = floor(uv.y * f * 2.0);
    let shift = sin(row*73.7+floor(globals.time_ms*0.018));
    return sample_scene(uv + n*shift*a*0.1);
}
