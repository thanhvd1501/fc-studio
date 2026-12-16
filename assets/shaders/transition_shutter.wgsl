fn tx_shutter(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    let stripe = floor(dot(q, vec2<f32>(-n.y,n.x))*f);
    return sample_scene(uv + n * a * select(-0.21, 0.21, fract(stripe*0.5)>0.1));
}
