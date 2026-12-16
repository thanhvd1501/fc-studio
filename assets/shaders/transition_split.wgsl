fn tx_split(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    let side = select(-1.0, 1.0, dot(q, n) > 0.0);
    return sample_scene(uv - n * side * a * 0.36);
}
