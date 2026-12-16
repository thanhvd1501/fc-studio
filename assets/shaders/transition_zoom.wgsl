fn tx_zoom(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    return sample_scene(0.5 + q / (1.0 + a * f * 0.14) + n * a * 0.04);
}
