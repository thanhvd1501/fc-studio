//! WGSL shader sources for the render graph.
//!
//! The shader bodies live as standalone `.wgsl` files under `assets/shaders/`
//! so they can be hot-reloaded while the app runs.  The crate embeds the
//! same files with `include_str!`, which keeps the built-in pipeline working
//! even when the assets directory is not shipped next to the binary.

/// Shared global uniform and spectrum declarations.
pub const GLOBALS_WGSL: &str = include_str!("../../../assets/shaders/globals.wgsl");

/// Full-screen triangle vertex shader shared by every pass.
pub const FULLSCREEN_WGSL: &str = include_str!("../../../assets/shaders/fullscreen.wgsl");

/// Background pass fragment shader.
pub const BACKGROUND_WGSL: &str = include_str!("../../../assets/shaders/background.wgsl");

/// Layer pass fragment shader.
pub const LAYER_WGSL: &str = include_str!("../../../assets/shaders/layer.wgsl");

/// Post-FX pass fragment shader.
pub const POSTFX_WGSL: &str = include_str!("../../../assets/shaders/postfx.wgsl");

/// Output pass fragment shader (ACES filmic tone mapping to sRGB).
pub const OUTPUT_WGSL: &str = include_str!("../../../assets/shaders/output.wgsl");

/// The named shader programs of the render graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShaderProgram {
    Background,
    Scene,
    Director,
    Layer,
    PostFx,
    Output,
}

impl ShaderProgram {
    /// Every program of the graph, in pipeline creation order.
    pub const ALL: [ShaderProgram; 6] = [
        ShaderProgram::Scene,
        ShaderProgram::Director,
        ShaderProgram::Background,
        ShaderProgram::Layer,
        ShaderProgram::PostFx,
        ShaderProgram::Output,
    ];

    /// The asset file name backing this program.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Background => "background.wgsl",
            Self::Scene => "scene.wgsl",
            Self::Director => "director.wgsl",
            Self::Layer => "layer.wgsl",
            Self::PostFx => "postfx.wgsl",
            Self::Output => "output.wgsl",
        }
    }

    /// The embedded source of this program.
    pub fn embedded_source(self) -> &'static str {
        match self {
            Self::Background => BACKGROUND_WGSL,
            Self::Scene => include_str!("../../../assets/shaders/scene.wgsl"),
            Self::Director => include_str!("../../../assets/shaders/director.wgsl"),
            Self::Layer => LAYER_WGSL,
            Self::PostFx => POSTFX_WGSL,
            Self::Output => OUTPUT_WGSL,
        }
    }

    /// The vertex shader shared by every program.
    pub fn vertex_source(self) -> &'static str {
        FULLSCREEN_WGSL
    }
}

/// Assemble a complete shader module source for a program.
///
/// The global uniforms and the full-screen vertex shader are prepended so a
/// shader author only writes the fragment stage.
pub fn assemble_source(program: ShaderProgram, fragment_body: &str) -> String {
    let mut segments = vec![GLOBALS_WGSL, FULLSCREEN_WGSL];
    segments.extend(parts(program).iter().map(|(_, source)| *source));
    segments.push(fragment_body);
    segments.join("\n")
}

macro_rules! shader_part {
    ($file:literal) => {
        (
            $file,
            include_str!(concat!("../../../assets/shaders/", $file)),
        )
    };
}
pub(crate) fn parts(program: ShaderProgram) -> &'static [(&'static str, &'static str)] {
    match program {
        ShaderProgram::Scene => &[
            shader_part!("radial_bars.wgsl"),
            shader_part!("silk_oscilloscope.wgsl"),
            shader_part!("dot_matrix_3d.wgsl"),
            shader_part!("liquid_wave.wgsl"),
            shader_part!("vinyl_vu.wgsl"),
            shader_part!("pulse_visualizers.wgsl"),
            shader_part!("neon_stage.wgsl"),
            shader_part!("rhythm_collection.wgsl"),
            shader_part!("illustrated_stages.wgsl"),
            shader_part!("studio_spectra.wgsl"),
            shader_part!("atmosphere.wgsl"),
            shader_part!("modern_atmospheres.wgsl"),
        ],
        ShaderProgram::Director => &[
            shader_part!("transition_split.wgsl"),
            shader_part!("transition_cube.wgsl"),
            shader_part!("transition_shutter.wgsl"),
            shader_part!("transition_zoom.wgsl"),
            shader_part!("transition_whirl.wgsl"),
            shader_part!("transition_slide.wgsl"),
            shader_part!("transition_fade.wgsl"),
            shader_part!("transition_iris.wgsl"),
            shader_part!("transition_wipe.wgsl"),
            shader_part!("transition_glitch.wgsl"),
            shader_part!("transition_ripple.wgsl"),
            shader_part!("transition_prism.wgsl"),
        ],
        _ => &[],
    }
}

/// The complete embedded source of a program.
pub fn embedded_module_source(program: ShaderProgram) -> String {
    assemble_source(program, program.embedded_source())
}
