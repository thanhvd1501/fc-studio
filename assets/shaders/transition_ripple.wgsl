fn tx_ripple(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    let r = length(q);
    return sample_scene(uv + q/max(r,0.001)*sin(r*f*3.0-a*6.0)*0.065*a + n*0.01*a);
}
