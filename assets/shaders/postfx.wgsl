// Rec.709 relative luminance of a linear colour.
fn luminance(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// One dual Kawase tap set: four diagonal samples averaged together.
fn kawase_tap(uv: vec2<f32>, offset: vec2<f32>) -> vec3<f32> {
    let a = textureSample(source_texture, linear_sampler, uv + offset).rgb;
    let b = textureSample(source_texture, linear_sampler, uv + vec2<f32>(offset.x, -offset.y)).rgb;
    let c = textureSample(source_texture, linear_sampler, uv - offset).rgb;
    let d = textureSample(source_texture, linear_sampler, uv - vec2<f32>(offset.x, -offset.y)).rgb;
    return (a + b + c + d) * 0.25;
}

// Rotate a hue around the achromatic axis.
fn rotate_hue(color: vec3<f32>, angle: f32) -> vec3<f32> {
    let cos_a = cos(angle);
    let sin_a = sin(angle);
    let matrix = mat3x3<f32>(
        vec3<f32>(0.299 + 0.701 * cos_a + 0.168 * sin_a, 0.299 - 0.299 * cos_a - 0.328 * sin_a, 0.299 - 0.299 * cos_a + 1.328 * sin_a),
        vec3<f32>(0.587 - 0.587 * cos_a + 0.330 * sin_a, 0.587 + 0.413 * cos_a + 0.035 * sin_a, 0.587 - 0.587 * cos_a - 0.845 * sin_a),
        vec3<f32>(0.114 - 0.114 * cos_a - 0.497 * sin_a, 0.114 - 0.114 * cos_a + 0.497 * sin_a, 0.114 + 0.886 * cos_a + 0.214 * sin_a)
    );
    return matrix * color;
}

@fragment
fn downsample(in: FullscreenOut) -> @location(0) vec4<f32> {
    let step = 1.0 / vec2<f32>(textureDimensions(source_texture));
    let rgb = (textureSample(source_texture, linear_sampler, in.uv).rgb + kawase_tap(in.uv, step)) * 0.5;
    let l = max(luminance(rgb), 0.00001);
    return vec4<f32>(rgb * max(l - params.options.y, 0.0) / l, 1.0);
}

@fragment
fn upsample(in: FullscreenOut) -> @location(0) vec4<f32> {
    let step = params.options.z / vec2<f32>(textureDimensions(source_texture));
    let x = vec2<f32>(step.x, 0.0);
    let y = vec2<f32>(0.0, step.y);
    let axial = textureSample(source_texture,linear_sampler,in.uv+x).rgb + textureSample(source_texture,linear_sampler,in.uv-x).rgb
              + textureSample(source_texture,linear_sampler,in.uv+y).rgb + textureSample(source_texture,linear_sampler,in.uv-y).rgb;
    return vec4<f32>((axial + 8.0*kawase_tap(in.uv, step*0.5))/12.0, 1.0);
}
@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let texel = 1.0 / vec2<f32>(textureDimensions(source_texture));
    let center = uv - vec2<f32>(0.5);

    // Chromatic aberration: sample R and B along the radial direction.
    let aberration_offset = center * params.options.w * texel;
    var color = textureSample(source_texture, linear_sampler, uv).rgb;
    if params.options.w != 0.0 {
        color.r = textureSample(source_texture, linear_sampler, uv + aberration_offset).r;
        color.b = textureSample(source_texture, linear_sampler, uv - aberration_offset).b;
    }

    // Dual Kawase bloom, using the pre-blurred bloom texture.
    let bloom = textureSample(auxiliary, linear_sampler, uv).rgb;
    color += bloom * params.options.x;
    // Harmonic colour grading: lift, gain, hue rotation, saturation.
    color = color * params.color.z + vec3<f32>(params.color.y * 0.15);
    if params.effects.x != 0.0 { color = rotate_hue(color, params.effects.x); }
    let grey = vec3<f32>(luminance(color));
    color = mix(grey, color, params.color.w);

    // Vignette.
    let dist = length(center * vec2<f32>(globals.aspect_ratio, 1.0));
    let falloff = (1.0 - smoothstep(0.25, 0.85, dist));
    color = color * mix(1.0, falloff, params.color.x);

    return vec4<f32>(max(color, vec3<f32>(0.0)), 1.0);
}
