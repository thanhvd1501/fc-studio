// Post-FX pass.
// Dual Kawase bloom, chromatic aberration, vignette and harmonic colour
// grading, all applied in the linear working space before tone mapping.

struct PostFxParams {
    // Bloom strength in [0,1].
    bloom: f32,
    // Bloom threshold in linear luminance.
    threshold: f32,
    // Bloom sample radius in pixels.
    radius: f32,
    // Chromatic aberration strength in pixels.
    aberration: f32,
    // Vignette strength in [0,1].
    vignette: f32,
    // Harmonic colour grading lift in [-1,1].
    lift: f32,
    // Harmonic colour grading gain in [0,2].
    gain: f32,
    // Harmonic colour grading saturation in [0,2].
    saturation: f32,
    // Angular rotation applied to the colour wheels, in radians.
    hue_rotation: f32,
};

@group(1) @binding(0) var<uniform> postfx: PostFxParams;
@group(1) @binding(1) var source_texture: texture_2d<f32>;
@group(1) @binding(2) var bloom_texture: texture_2d<f32>;
@group(1) @binding(3) var linear_sampler: sampler;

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
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let texel = 1.0 / vec2<f32>(textureDimensions(source_texture));
    let center = uv - vec2<f32>(0.5);

    // Chromatic aberration: sample R and B along the radial direction.
    let aberration_offset = center * postfx.aberration * 0.01;
    var color = vec3<f32>(
        textureSample(source_texture, linear_sampler, uv + aberration_offset).r,
        textureSample(source_texture, linear_sampler, uv).g,
        textureSample(source_texture, linear_sampler, uv - aberration_offset).b
    );

    // Dual Kawase bloom, using the pre-blurred bloom texture.
    let bloom = textureSample(bloom_texture, linear_sampler, uv).rgb;
    let bloom_mask = smoothstep(postfx.threshold, postfx.threshold + 0.35, luminance(color));
    color = color + bloom * postfx.bloom * bloom_mask;

    // Harmonic colour grading: lift, gain, hue rotation, saturation.
    color = color * (postfx.gain + 1.0) + vec3<f32>(postfx.lift * 0.15);
    color = rotate_hue(color, postfx.hue_rotation);
    let grey = vec3<f32>(luminance(color));
    color = mix(grey, color, postfx.saturation);

    // Vignette.
    let dist = length(center * vec2<f32>(globals.aspect_ratio, 1.0));
    let falloff = smoothstep(0.85, 0.25, dist);
    color = color * mix(1.0, falloff, postfx.vignette);

    return vec4<f32>(max(color, vec3<f32>(0.0)), 1.0);
}
