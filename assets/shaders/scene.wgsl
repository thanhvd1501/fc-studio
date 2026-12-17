fn coverage(distance: f32) -> f32 {
    let width = max(fwidth(distance), 0.0001);
    return 1.0 - smoothstep(-width, width, distance);
}
@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {
    let center = (in.uv - 0.5) * vec2<f32>(globals.aspect_ratio, 1.0);
    let p = (in.uv - 0.5 - params.transform.xy) * vec2<f32>(globals.aspect_ratio, 1.0) / params.transform.z;
    var light: vec3<f32>;
    switch u32(params.options.x) {
        case 0u: {light = radial_bars(p);}
        case 1u: {light = silk_oscilloscope(p);}
        case 2u: {light = dot_matrix_3d(p);}
        case 3u: {light = liquid_wave(p);}
        case 4u: {light = vinyl_vu(p);}
        case 5u: {light = ecg_ring(p);}
        case 6u: {light = ecg_line(p);}
        case 7u: {light = radial_spikes(p);}
        case 8u: {light = dual_mirror_wave(p);}
        case 9u: {light = orbit_pulse_ring(p);}
        case 10u: {light = neon_ring(p, false) * tile_clearance(center);}
        case 11u: {light = (neon_ring(p, true) + prism_ribbons(p)) * tile_clearance(center);}
        case 12u, 13u, 14u, 15u, 16u, 17u, 18u, 19u, 20u, 21u: {
            light = rhythm_scene(p, u32(params.options.x)) * tile_clearance(center);
        }
        case 22u, 23u, 24u, 25u, 26u: {
            light = illustrated_stage(p, u32(params.options.x)) * tile_clearance(center);
        }
        case 27u, 28u, 29u, 30u, 31u, 32u, 33u, 34u, 35u, 36u: {
            light = studio_spectrum(p, u32(params.options.x)) * tile_clearance(center);
        }
        default: {light = vec3<f32>(0.0);}
    }
    var color = textureSampleLevel(source_texture, linear_sampler, in.uv, 0.0).rgb + light * params.transform.w;
    let air = u32(params.options.z);
    if air >= 7u {
        // Keep bright media, spectrum lines and the optional center artwork clear.
        let peak = max(color.r, max(color.g, color.b));
        let room = (1.0 - smoothstep(0.10, 0.96, peak)) * tile_clearance(center);
        color += modern_atmosphere(center, air) * room;
    } else if air > 0u {
        color += atmosphere(center, air);
    }
    // These stages aim their own lights from landmarks in the artwork.
    let aimed = params.options.x == 22.0 || params.options.x == 23.0 || params.options.x == 25.0;
    if params.options.w > 0.0 && !aimed {color += stage_lights(center) * tile_clearance(center);}
    return vec4<f32>(color, 1.0);
}
