fn tx_prism(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let d = n * a * f * 0.003;
    return vec3<f32>(sample_scene(uv+d).r, sample_scene(uv).g, sample_scene(uv-d).b);
}
