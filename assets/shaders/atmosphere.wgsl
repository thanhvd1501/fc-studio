fn hash_cell(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(27.17, 113.51))) * 4375.13);
}
fn noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash_cell(cell), hash_cell(cell + vec2<f32>(1, 0)), w.x),
               mix(hash_cell(cell + vec2<f32>(0, 1)), hash_cell(cell + 1.0), w.x), w.y);
}
fn atmosphere(p: vec2<f32>, mode: u32) -> vec3<f32> {
    let t = globals.time_ms * 0.0001;
    var q = p * vec2<f32>(3.0, 5.0) + vec2<f32>(t, -0.4 * t);
    var cloud = 0.0;
    var amplitude = 0.5;
    for (var i = 0; i < 4; i++) {
        cloud += amplitude * noise(q);
        q = vec2<f32>(1.74*q.x - q.y, q.x + 1.74*q.y) + 9.7;
        amplitude *= 0.5;
    }
    var tint = globals.palette_glow.rgb;
    var mask = exp(-7.0 * abs(p.y - 0.1));
    switch mode {
        case 2u: {mask = exp(-8.0 * abs(p.y + sin(4.0*p.x + cloud)*0.2)); tint = globals.palette_secondary.rgb;}
        case 3u: {mask = smoothstep(0.25, 0.7, cloud) * (0.6 + 0.4*sin(p.x*11.0+t));}
        case 4u: {mask = exp(-3.0 * abs(p.x + 0.6)); tint = vec3<f32>(1.0, 0.48, 0.15);}
        case 5u: {mask = exp(-17.0*abs(p.y + p.x*0.32)); tint = 0.5 + 0.5*cos(vec3<f32>(0,2,4) + p.x*9.0);}
        case 6u: {mask = 0.55 + 0.4*sin(cloud*9.0 + p.y*4.0); tint = globals.palette_accent.rgb;}
        default: {}
    }
    return tint * cloud * mask * 0.55;
}
