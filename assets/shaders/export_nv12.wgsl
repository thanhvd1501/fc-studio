@group(0) @binding(0) var hdr: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> nv12: array<u32>;

fn nonlinear(p: vec2<u32>) -> vec3<f32> {
    let x = max(textureLoad(hdr, p, 0).rgb, vec3<f32>(0));
    let mapped = clamp(x * (2.51*x + 0.03) / (x * (2.43*x + 0.59) + 0.14), vec3<f32>(0), vec3<f32>(1));
    return select(1.099 * pow(mapped, vec3<f32>(0.45)) - 0.099, 4.5*mapped, mapped < vec3<f32>(0.018));
}

// Four columns by two rows own two luma words and one chroma word.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(hdr);
    let p = id.xy * vec2<u32>(4, 2);
    if any(p >= size) { return; }
    let stride = size.x / 4u;
    var chroma: array<vec2<f32>, 2>;
    for (var row = 0u; row < 2u; row++) {
        var word = 0u;
        for (var col = 0u; col < 4u; col++) {
            let rgb = nonlinear(p + vec2<u32>(col,row));
            let y = dot(rgb, vec3<f32>(0.2126,0.7152,0.0722));
            word |= u32(round(16.0+219.0*y)) << (8u*col);
            chroma[col/2u] += vec2<f32>((rgb.b-y)/1.8556, (rgb.r-y)/1.5748);
        }
        nv12[(p.y+row)*stride+id.x] = word;
    }
    let uv = vec4<u32>(round(128.0 + 56.0 * vec4<f32>(chroma[0],chroma[1])));
    nv12[size.y*stride+id.y*stride+id.x] = uv.x | (uv.y<<8u) | (uv.z<<16u) | (uv.w<<24u);
}
