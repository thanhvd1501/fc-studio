fn sample_scene(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(source_texture, linear_sampler, uv, 0.0).rgb;
}
@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    // Cubic Bezier with control values [0, 0, 1, 1].
    let u = params.transform.x;
    let eased = u * u * (3.0 - 2.0 * u);
    // Let real attacks displace the camera briefly. A held bass note should
    // not keep shaking the spectrum after its leading edge has passed.
    let beat = beat_metrics();
    let kick = clamp(params.effects.y, 0.0, 1.0) * params.transform.w;
    let shake = vec2<f32>(beat.high - beat.bass, -0.45 - 0.45 * beat.sub_bass) * 0.018 * kick;
    let uv = (in.uv - 0.5) / (1.0 + 0.45 * eased * params.transform.z)
        + 0.5 + shake + vec2<f32>(0.19, -0.07)*eased*params.transform.y;
    let n = vec2<f32>(cos(params.options.z), sin(params.options.z));
    let f = params.options.w;
    let a = sin(3.14159265 * params.options.y) * params.effects.x;
    var color: vec3<f32>;
    switch u32(params.options.x) {
        case 1u: {color = tx_split(uv,n,f,a);}
        case 2u: {color = tx_cube(uv,n,f,a);}
        case 3u: {color = tx_shutter(uv,n,f,a);}
        case 4u: {color = tx_zoom(uv,n,f,a);}
        case 5u: {color = tx_whirl(uv,n,f,a);}
        case 6u: {color = tx_slide(uv,n,f,a);}
        case 7u: {color = tx_fade(uv,n,f,a);}
        case 8u: {color = tx_iris(uv,n,f,a);}
        case 9u: {color = tx_wipe(uv,n,f,a);}
        case 10u: {color = tx_glitch(uv,n,f,a);}
        case 11u: {color = tx_ripple(uv,n,f,a);}
        case 12u: {color = tx_prism(uv,n,f,a);}
        default: {color = sample_scene(uv);}
    }
    return vec4<f32>(color,1.0);
}
