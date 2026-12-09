// Layer pass.
// Draws a textured layer (image, video plane or pre-comp result) with the
// layer transform and opacity. Blending is performed by the fixed-function
// blend unit selected from the schema blend mode.

struct LayerParams {
    // 0 = solid colour, 1 = texture
    mode: u32,
    _padding: vec3<u32>,
    color: vec4<f32>,
};

@group(1) @binding(0) var<uniform> layer: LayerParams;
@group(1) @binding(1) var layer_texture: texture_2d<f32>;
@group(1) @binding(2) var layer_sampler: sampler;

// Rotate, scale and translate a UV coordinate around the centre.
fn apply_transform(uv: vec2<f32>) -> vec2<f32> {
    let centered = uv - vec2<f32>(0.5);
    let scaled = centered / max(layer_transform.scale, vec2<f32>(0.0001));
    let cos_r = cos(layer_transform.rotation);
    let sin_r = sin(layer_transform.rotation);
    let rotated = vec2<f32>(
        scaled.x * cos_r - scaled.y * sin_r,
        scaled.x * sin_r + scaled.y * cos_r
    );
    return rotated + vec2<f32>(0.5) + layer_transform.translation;
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    var color = layer.color.rgb;
    var alpha = layer.color.a;

    if layer.mode == 1u {
        let uv = apply_transform(in.uv);
        let sampled = textureSample(layer_texture, layer_sampler, uv);
        color = sampled.rgb;
        alpha = sampled.a;
    }

    alpha = alpha * layer_transform.opacity;
    return vec4<f32>(color * alpha, alpha);
}
