fn tx_wipe(uv: vec2<f32>, n: vec2<f32>, f: f32, a: f32) -> vec3<f32> {
    let q = uv - 0.5;
    let edge = dot(q,n) + 0.5;
    return mix(sample_scene(uv), globals.palette_glow.rgb, a*(1.0-smoothstep(a-1.0/f,a,edge)));
}
