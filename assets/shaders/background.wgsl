// Procedural depth field used by the parallax background mode.
fn depth_field(uv: vec2<f32>) -> f32 {
    let scaled = uv * vec2<f32>(6.0, 3.0);
    let cell = floor(scaled);
    let local = fract(scaled);
    let seed = fract(sin(dot(cell, vec2<f32>(12.9898, 78.233))) * 43758.5453);
    let pulse = 0.5 + 0.5 * sin(globals.time_ms * 0.001 + seed * 6.2831);
    let height = mix(seed, pulse, 0.35);
    return height * (1.0 - local.x * local.y * 0.5);
}

// CSS-style cover: narrow the sampled dimension, preserving image proportions.
fn cover_uv(uv: vec2<f32>, image_size: vec2<u32>, target_aspect: f32) -> vec2<f32> {
    let image_aspect = f32(image_size.x) / f32(image_size.y);
    let crop = vec2<f32>(min(target_aspect / image_aspect, 1.0), min(image_aspect / target_aspect, 1.0));
    return (uv - 0.5) * crop + 0.5;
}

fn scene_image_aspect() -> f32 {
    // The frame size is preferred; retain compatibility with older hot-reload callers.
    return select(globals.aspect_ratio, params.effects.y, params.effects.y > 0.0);
}

fn center_image(under: vec3<f32>, uv: vec2<f32>, shape: f32) -> vec3<f32> {
    // Normalize both axes in units of frame height; size is relative to the
    // shorter dimension so squares and circles survive portrait layouts.
    let aspect = scene_image_aspect();
    let p = (uv - 0.5) * vec2<f32>(aspect, 1.0);
    let half_size = params.effects.z * min(1.0, aspect);
    let sd = center_tile_distance(p, half_size, shape);
    let aa = max(fwidth(sd), 0.0001);
    let mask = 1.0 - smoothstep(-aa, aa, sd);
    let shadow = 1.0 - 0.19 * exp(-max(sd, 0.0) / (0.11 * half_size));
    let tile_uv = p / (2.0 * half_size) + 0.5;
    let photo = textureSampleLevel(backdrop, linear_sampler, cover_uv(tile_uv, textureDimensions(backdrop, 0), 1.0), 0.0);
    // The PNG/WebP alpha reveals the full-scene background beneath the tile.
    return mix(under * mix(shadow, 1.0, mask), photo.rgb, mask * photo.a);
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    var color: vec3<f32>;

    if params.options.x == 1.0 {
        // NV12 video: the UV plane is half resolution and interleaved U/V.
        let video_uv = (uv - 0.5) / max(params.transform.xy, vec2<f32>(0.001)) + 0.5;
        let y_sample = textureSample(source_texture, linear_sampler, video_uv).r;
        let uv_sample = textureSample(auxiliary, linear_sampler, video_uv).rg;
        let inside = all(video_uv >= vec2<f32>(0.0)) && all(video_uv <= vec2<f32>(1.0));
        let alpha = select(0.0, params.transform.z, inside);
        color = mix(globals.palette_background.rgb, nv12_to_linear(y_sample, uv_sample), alpha);
    } else if params.options.x == 2.0 {
        // Depth parallax: sample the field twice with an offset driven by the
        // pointer-free parallax amount, then shade by the height difference.
        let shift = vec2<f32>(params.options.y, params.options.y * 0.35);
        let near = depth_field(uv);
        let far = depth_field(uv + shift);
        let relief = clamp((near - far) * 4.0 + 0.5, 0.0, 1.0);
        let base = mix(globals.palette_background.rgb, globals.palette_primary.rgb, relief * 0.6);
        color = base * (0.85 + 0.15 * relief);
    } else if params.options.x == 3.0 || params.options.x == 4.0 {
        var sample_uv = uv;
        if params.options.w > 0.0 {
            sample_uv = cover_uv(sample_uv, textureDimensions(source_texture, 0), scene_image_aspect());
        }
        if params.options.x == 4.0 {
            let depth = textureSample(auxiliary, linear_sampler, sample_uv).r - 0.5;
            sample_uv += params.options.yz * depth;
        }
        color = textureSample(source_texture, linear_sampler, sample_uv).rgb;
    } else {
        // Solid mood background with a slow audio-reactive gradient.
        let energy = spectrum_at(0.35);
        let gradient = clamp(uv.y + energy * 0.15, 0.0, 1.0);
        color = mix(
            globals.palette_background.rgb,
            globals.palette_secondary.rgb,
            gradient * 0.35
        );
    }

    color = mix(color, color * params.color.rgb, params.color.a);
    if params.effects.x > 0.0 {
        color = center_image(color, uv, params.effects.x);
    }
    return vec4<f32>(color, 1.0);
}
