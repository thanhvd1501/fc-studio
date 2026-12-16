fn tx_iris(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    let d = length(q * vec2<f32>(globals.aspect_ratio,1.0) - n*0.1);
    return mix(sample_scene(uv), globals.palette_background.rgb, smoothstep(1.0-a,1.0-a+1.0/f,d)*a);
}
