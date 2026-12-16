struct Field {
    motion: vec4<f32>, // seconds, bass, wind, species
    palette_a: vec4<f32>,
    palette_b: vec4<f32>,
}
struct Particle {
    position_size: vec4<f32>,
    tint_mode: vec4<f32>,
}
@group(0) @binding(0) var<uniform> field: Field;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;

fn random(seed: u32) -> f32 {
    var bits = seed * 747796405u + 2891336453u;
    bits = ((bits >> ((bits >> 28u) + 4u)) ^ bits) * 277803737u;
    return f32((bits >> 22u) ^ bits) / 4294967296.0;
}

@compute @workgroup_size(64)
fn simulate(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&particles) {return;}
    let seed = id.x * 4u;
    let depth = random(seed);
    let t = field.motion.x;
    let bass = clamp(field.motion.y, 0.0, 1.0);
    let species = u32(field.motion.w);
    let speed = select(0.035, -0.42, species == 4u) * (0.4 + depth);
    let phase = 6.283 * random(seed + 1u);
    let drift = t * field.motion.z * 0.075 + sin(t * 0.7 + phase) * (0.015 + bass * 0.03);
    let pos = fract(vec2<f32>(random(seed + 2u) + drift, random(seed + 3u) + t*speed)) * 2.0 - 1.0;
    var size = vec2<f32>(0.002 + depth * 0.005) * (1.0 + bass);
    var tint = mix(field.palette_a.rgb, field.palette_b.rgb, depth);
    switch species {
        case 0u: {tint = mix(tint, vec3<f32>(1.0,0.72,0.36),0.65);}
        case 1u: {tint = mix(vec3<f32>(1,0.08,0.01),vec3<f32>(1,0.55,0.12),depth); size.y *= 1.8;}
        case 2u: {tint *= 0.55 + 0.45*sin(phase + t*2.8);}
        case 3u: {size *= 2.3;}
        default: {size *= vec2<f32>(0.5,4.5);}
    }
    size.x /= field.palette_a.w;
    particles[id.x] = Particle(vec4<f32>(pos,size),vec4<f32>(tint,f32(species)));
}
struct Sprite {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) tint: vec4<f32>,
}
@vertex
fn sprite(@builtin(vertex_index) i: u32, @location(0) rect: vec4<f32>, @location(1) tint: vec4<f32>) -> Sprite {
    var corners = array<vec2<f32>,6>(vec2<f32>(-1,-1),vec2<f32>(1,-1),vec2<f32>(-1,1),
        vec2<f32>(-1,1),vec2<f32>(1,-1),vec2<f32>(1,1));
    let local = corners[i];
    return Sprite(vec4<f32>(rect.xy + local * rect.zw,0,1), local, tint);
}
@fragment
fn shade(in: Sprite) -> @location(0) vec4<f32> {
    let r = length(in.local);
    var alpha = max(1.0-r,0.0);
    if in.tint.w == 0.0 {alpha *= 0.3 + smoothstep(0.4,0.75,r);}
    if in.tint.w == 3.0 {alpha *= exp(-14.0 * min(abs(in.local.x),abs(in.local.y)));}
    return vec4<f32>(in.tint.rgb * alpha, alpha);
}
