fn tx_slide(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    return sample_scene(fract(uv - n * a * (0.25 + f*0.022)));
}
