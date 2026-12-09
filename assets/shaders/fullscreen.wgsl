// Full-screen triangle shared by every render-graph pass.
// The fragment stage receives interpolated UV coordinates in [0,1].

struct FullscreenOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullscreenOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );

    let position = positions[index];
    var out: FullscreenOut;
    out.position = vec4<f32>(position, 0.0, 1.0);
    // Flip Y so UV origin is the top-left of the render target.
    out.uv = vec2<f32>(position.x * 0.5 + 0.5, 0.5 - position.y * 0.5);
    return out;
}
