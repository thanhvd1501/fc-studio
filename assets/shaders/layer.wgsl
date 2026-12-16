@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let aspect = vec2<f32>(globals.aspect_ratio, 1.0);
    let p = (in.uv - 0.5 - params.transform.xy) * aspect;
    let c = cos(params.effects.x);
    let s = sin(params.effects.x);
    let uv = vec2<f32>(c*p.x+s*p.y, -s*p.x+c*p.y) / aspect / params.transform.zw + 0.5;
    var src = params.color;
    if params.options.x == 1.0 {
        src = textureSample(source_texture, linear_sampler, uv);
    } else if params.options.x == 2.0 {
        src = vec4<f32>(nv12_to_linear(textureSample(source_texture, linear_sampler, uv).r,
            textureSample(auxiliary, linear_sampler, uv).rg), 1.0);
    }
    if params.effects.w < 0.5 { src = vec4<f32>(src.rgb * src.a, src.a); }
    src *= params.effects.y;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) { src = vec4<f32>(0.0); }
    if params.effects.z > 0.5 {
        let dst = textureSample(backdrop, linear_sampler, in.uv);
        let product = src.rgb * dst.rgb;
        var blended = select(2.0*product, vec3<f32>(src.a*dst.a)-2.0*(dst.a-dst.rgb)*(src.a-src.rgb), 2.0*dst.rgb > vec3<f32>(dst.a));
        if params.effects.z > 1.5 { blended = product; }
        return vec4<f32>(src.rgb*(1.0-dst.a)+dst.rgb*(1.0-src.a)+blended, src.a+dst.a*(1.0-src.a));
    }
    return src;
}
