// Output pass.
// ACES filmic tone mapping from the linear working space to sRGB.

struct OutputParams {
    // Exposure applied before tone mapping.
    exposure: f32,
    // Contrast pivot in [0,1].
    pivot: f32,
    // Overall output gain.
    output_gain: f32,
    // Saturation applied after tone mapping.
    saturation: f32,
};

@group(1) @binding(0) var<uniform> output: OutputParams;
@group(1) @binding(1) var source_texture: texture_2d<f32>;
@group(1) @binding(2) var linear_sampler: sampler;

// ACES filmic tone mapping (Narkowicz fit).
fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Linear light to sRGB encoded output.
fn linear_to_srgb(value: vec3<f32>) -> vec3<f32> {
    let low = value * 12.92;
    let high = 1.055 * pow(max(value, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, value <= vec3<f32>(0.003_130_8));
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let sampled = textureSample(source_texture, linear_sampler, in.uv).rgb;
    var color = sampled * output.exposure;
    color = aces_filmic(color);

    // Contrast around the pivot.
    color = pow(max(color, vec3<f32>(0.0)), vec3<f32>(output.pivot / 0.18));
    color = color * output.output_gain;

    // Saturation in display space.
    let grey = vec3<f32>(dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)));
    color = mix(grey, color, output.saturation);

    return vec4<f32>(linear_to_srgb(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0))), 1.0);
}
