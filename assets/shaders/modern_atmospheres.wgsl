// Frame-relative placement, but circular details use the real target aspect.
// Each mode runs alone, without history, extra textures or a ray-march.
fn bokeh_plane(q: vec2<f32>) -> vec3<f32> {
    let cell = floor(q);
    let seed = hash_cell(cell);
    let offset = vec2<f32>(seed, hash_cell(cell + 31.0)) - 0.5;
    // Even the softest edge fits in one cell; no seams as disks drift.
    let r = length(fract(q) - 0.5 - offset * 0.39);
    let radius = 0.065 + 0.15 * seed;
    let disk = 1.0 - smoothstep(radius - 0.052, radius + 0.075, r);
    let rim = 1.0 - smoothstep(0.0, 0.047, abs(r - radius));
    let hue = mix(globals.palette_primary.rgb, globals.palette_accent.rgb, seed);
    return hue * (0.077 * disk + 0.038 * rim) * smoothstep(0.12, 0.72, seed);
}

fn modern_atmosphere(center: vec2<f32>, mode: u32) -> vec3<f32> {
    let p = stage_coords(center);
    let frame = vec2<f32>(center.x / globals.aspect_ratio, center.y);
    let t = globals.time_ms * 0.00016;
    let drift = params.color.y * t;
    let x = frame.x - 0.055 * drift;
    let y = frame.y;
    let primary = globals.palette_primary.rgb;
    let secondary = globals.palette_secondary.rgb;
    let accent = globals.palette_accent.rgb;
    let glow = globals.palette_glow.rgb;
    var result = vec3<f32>(0.0);
    switch mode {
        case 7u: { // Silk curtain: an undulating lower edge with vertical pleats.
            let u = x + 0.045 * sin(11.0*x + t) + 0.08*y;
            let edge = y + 0.15 + 0.10*sin(8.0*u - t) + 0.035*sin(21.0*u + t);
            let folds = 0.55 + 0.21*sin(93.0*u + t) + 0.24*sin(37.0*u - t);
            let fabric = exp(-abs(edge) * select(5.8, 44.0, edge > 0.0));
            let tint = mix(primary, accent, 0.5 + 0.5*sin(6.0*u + 1.8*y - t));
            result = 0.18 * fabric * folds * tint + glow * 0.040 * exp(-abs(edge)*110.0);
        }
        case 8u: { // Soft shafts fan out from just above the frame.
            let angle = (frame.x + 0.34) / (y + 0.82) - 0.07*sin(t + drift);
            let rays = noise(vec2<f32>(angle*9.0, 1.1+t*0.28))
                * (0.60 + 0.40*noise(vec2<f32>(angle*34.0, t*0.42)));
            let cone = exp(-2.2 * abs(angle - 0.53)) * (0.5-y);
            result = mix(accent, glow, rays) * cone * (0.055 + 0.37*rays*rays);
        }
        case 9u: { // Grazing lunar corona with a fine, cool outer arc.
            let focus = vec2<f32>((0.28+0.038*sin(t+drift))*stage_aspect(), -0.28+0.025*sin(t));
            let r = length(p - focus);
            let d = r - 0.186 - 0.008*cos(t);
            result = glow * (0.16*exp(-11.0*r) + 0.084*exp(-38.0*abs(d)))
                + accent * 0.065*exp(-150.0*abs(d)) + secondary * 0.055*exp(-64.0*abs(d-0.048));
        }
        case 10u: { // Two planes at different focal depths and drift speeds.
            result = bokeh_plane(p*3.6 + vec2<f32>(-0.21*drift, 0.35*t))
                + 0.60*bokeh_plane(p*8.8 + vec2<f32>(8.4-0.13*drift, 0.17*t));
        }
        case 11u: { // Diagonal nebula, folded by two scales of vapor.
            let q = vec2<f32>(x*4.9, y*5.3 - t*0.12);
            let haze = noise(q);
            let dust = noise(q*2.7 + haze*1.8);
            let veil = y + 0.62*frame.x + 0.14 + 0.29*(haze-0.5) + 0.12*(dust-0.5);
            result = mix(secondary, accent, dust) * exp(-10.0*abs(veil)) * (0.04 + 0.14*haze)
                + primary * dust * 0.056*exp(-32.0*abs(veil+0.08));
        }
        case 12u: { // Refracted caustic network over the lower foreground.
            let q = vec2<f32>(p.x*10.0-drift, y*24.0);
            let a = sin(q.x+t+1.4*cos(q.y*0.75-t)) + cos(q.y+1.7*sin(q.x-t));
            let b = sin(q.x*1.54+q.y*0.48-t) + cos(q.y*1.63+t+0.9*a);
            let ridge = min(abs(a), abs(b));
            result = mix(primary, glow, 0.5+0.25*b) * smoothstep(-0.05,0.50,y)
                * (0.081*exp(-7.0*ridge) + 0.023*exp(-1.6*ridge));
        }
        case 13u: { // Two soft dune crests move past one another in parallax.
            let front = y - 0.32 - 0.07*sin(7.0*x-t) - 0.055*sin(13.0*x+0.42*t);
            let back = y - 0.24 + 0.10*sin(5.0*x+t*0.53) + 0.025*sin(12.0*x-t);
            let fill = exp(-abs(front)*select(54.0,10.0,front > 0.0));
            result = (0.083*primary + 0.036*accent*exp(-90.0*abs(front))) * fill
                + 0.090*secondary * exp(-abs(back)*select(52.0,8.0,back > 0.0))
                    * (1.0-smoothstep(-0.03,0.02,front));
        }
        case 14u: { // Anamorphic streak, diffused source and secondary ghost.
            let focus = vec2<f32>(-0.31+0.072*sin(t+drift), -0.21+0.023*cos(t));
            let q = frame - focus;
            let beam = exp(-abs(q.x)*4.4 - abs(q.y)*215.0);
            let flare = length(q * vec2<f32>(stage_aspect(),1.0));
            let ghost = length((frame + focus*0.93) * vec2<f32>(stage_aspect(),1.0));
            result = primary * (0.16*beam + 0.17*exp(-13.0*flare))
                + glow * 0.28*exp(-95.0*flare) + accent * 0.06*exp(-40.0*abs(ghost-0.062));
        }
        default: {}
    }
    // Soft opening for a centered title, even without center artwork.
    return result * smoothstep(0.085, 0.26, length(frame * vec2<f32>(1.0, 1.5)));
}
