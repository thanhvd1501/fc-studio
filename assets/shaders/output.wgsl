// ACES filmic tone mapping (Narkowicz fit).
fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let color = aces_filmic(max(textureSample(source_texture, linear_sampler, in.uv).rgb, vec3<f32>(0.0)));
    return vec4<f32>(color, 1.0);
}
