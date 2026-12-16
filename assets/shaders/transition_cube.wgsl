fn tx_cube(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    let x = dot(q,n);
    let face = sign(x);
    return sample_scene(0.5 + q / (1.0 + a * (0.5 + abs(x))) + n * face * a * 0.18) * (1.0 - 0.5 * a * abs(x));
}
