fn tx_whirl(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    let theta = a * (1.8 - length(q)) * (n.x + 0.6) * f * 0.08;
    return sample_scene(0.5 + vec2<f32>(cos(theta)*q.x-sin(theta)*q.y, sin(theta)*q.x+cos(theta)*q.y));
}
