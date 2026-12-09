use serde::{Deserialize, Serialize};
use specta::Type;

/// Logical viewport bounds received from the transparent desktop frontend.
/// Coordinates and dimensions are CSS pixels relative to the host client area.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ViewportRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub dpi_scale: f64,
}

impl ViewportRect {
    /// Reject malformed IPC geometry before it can reach the native renderer.
    pub fn validate(&self) -> Result<(), AppError> {
        if !self.x.is_finite() || !self.y.is_finite() {
            return Err(AppError::validation(
                "viewport x and y must be finite CSS-pixel coordinates",
            ));
        }
        if !self.width.is_finite()
            || !self.height.is_finite()
            || self.width < 0.0
            || self.height < 0.0
        {
            return Err(AppError::validation(
                "viewport width and height must be finite and non-negative",
            ));
        }
        if !self.dpi_scale.is_finite() || self.dpi_scale <= 0.0 {
            return Err(AppError::validation(
                "viewport dpiScale must be finite and greater than zero",
            ));
        }
        Ok(())
    }

    /// Convert CSS-pixel edges to a clamped physical-pixel scissor rectangle.
    /// Rounding edges independently avoids cumulative width drift at fractional DPI.
    pub fn physical_clip(
        &self,
        surface_width: u32,
        surface_height: u32,
    ) -> Option<(u32, u32, u32, u32)> {
        self.validate().ok()?;
        if self.width == 0.0 || self.height == 0.0 || surface_width == 0 || surface_height == 0 {
            return None;
        }
        let left = (self.x * self.dpi_scale)
            .floor()
            .clamp(0.0, surface_width as f64);
        let top = (self.y * self.dpi_scale)
            .floor()
            .clamp(0.0, surface_height as f64);
        let right = ((self.x + self.width) * self.dpi_scale)
            .ceil()
            .clamp(0.0, surface_width as f64);
        let bottom = ((self.y + self.height) * self.dpi_scale)
            .ceil()
            .clamp(0.0, surface_height as f64);
        if right <= left || bottom <= top {
            return None;
        }
        Some((
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub schema_version: String,
    pub id: String,
    pub name: String,
    pub main_composition_id: String,
    pub compositions: Vec<Composition>,
    pub mood_palette: MoodPalette,
    pub quick_metadata: QuickMetadata,
    pub audio_settings: AudioSettings,
    pub lyric_document: LyricDocument,
    pub transitions: Vec<TransitionClip>,
    pub export_config: ExportConfig,
}

impl Default for Project {
    fn default() -> Self {
        let main = Composition::main("main", "Main Comp");
        Self {
            schema_version: "1.0".into(),
            id: "project-1".into(),
            name: "Untitled Project".into(),
            main_composition_id: main.id.clone(),
            compositions: vec![main],
            mood_palette: MoodPalette::default(),
            quick_metadata: QuickMetadata::default(),
            audio_settings: AudioSettings::default(),
            lyric_document: LyricDocument::default(),
            transitions: Vec::new(),
            export_config: ExportConfig::default(),
        }
    }
}

impl Project {
    pub fn to_json(&self) -> Result<String, AppError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| AppError::serialization(e.to_string()))
    }

    pub fn from_json(json: &str) -> Result<Self, AppError> {
        let project: Self =
            serde_json::from_str(json).map_err(|e| AppError::deserialization(e.to_string()))?;
        project.validate()?;
        Ok(project)
    }

    /// Validates invariants that are shared by the editor, renderer and exporter.
    pub fn validate(&self) -> Result<(), AppError> {
        if self.schema_version.trim().is_empty() {
            return Err(AppError::validation("schemaVersion must not be empty"));
        }
        if self.id.trim().is_empty() {
            return Err(AppError::validation("project id must not be empty"));
        }
        if self.compositions.is_empty() {
            return Err(AppError::validation(
                "a project needs at least one composition",
            ));
        }
        let main_count = self
            .compositions
            .iter()
            .filter(|c| c.role == CompositionRole::Main)
            .count();
        if main_count != 1 {
            return Err(AppError::validation(
                "a project needs exactly one main composition",
            ));
        }
        let main = self
            .compositions
            .iter()
            .find(|c| c.role == CompositionRole::Main)
            .ok_or_else(|| AppError::validation("main composition is missing"))?;
        if main.id != self.main_composition_id {
            return Err(AppError::validation(
                "mainCompositionId does not reference the main composition",
            ));
        }
        for composition in &self.compositions {
            if composition.id.trim().is_empty() || composition.name.trim().is_empty() {
                return Err(AppError::validation(
                    "composition id and name must not be empty",
                ));
            }
            if composition.width == 0 || composition.height == 0 {
                return Err(AppError::validation(
                    "composition dimensions must be greater than zero",
                ));
            }
            if !composition.frame_rate.is_finite() || composition.frame_rate <= 0.0 {
                return Err(AppError::validation(
                    "composition frameRate must be finite and greater than zero",
                ));
            }
            for layer in &composition.layers {
                if layer.id.trim().is_empty() || layer.name.trim().is_empty() {
                    return Err(AppError::validation("layer id and name must not be empty"));
                }
                if layer.start_ms > layer.end_ms {
                    return Err(AppError::validation(
                        "layer startMs must not be after endMs",
                    ));
                }
                if !layer.opacity.is_finite() || !(0.0..=1.0).contains(&layer.opacity) {
                    return Err(AppError::validation(
                        "layer opacity must be between 0 and 1",
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Composition {
    pub id: String,
    pub name: String,
    pub role: CompositionRole,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f32,
    pub duration_ms: u32,
    pub layers: Vec<Layer>,
    pub pre_composition_ids: Vec<String>,
    pub render_passes: Vec<RenderPass>,
}

impl Composition {
    pub fn main(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            role: CompositionRole::Main,
            ..Self::default()
        }
    }

    pub fn pre_comp(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            role: CompositionRole::PreComp,
            ..Self::default()
        }
    }
}

impl Default for Composition {
    fn default() -> Self {
        Self {
            id: "composition-1".into(),
            name: "Composition".into(),
            role: CompositionRole::Main,
            width: 1920,
            height: 1080,
            frame_rate: 60.0,
            duration_ms: 0,
            layers: Vec::new(),
            pre_composition_ids: Vec::new(),
            render_passes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CompositionRole {
    Main,
    PreComp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RenderPass {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub order: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub blend_mode: BlendMode,
    pub start_ms: u32,
    pub end_ms: u32,
    pub opacity: f32,
    pub transform: Transform,
    pub kind: LayerKind,
    pub source_id: Option<String>,
    pub audio_bindings: Vec<AudioBinding>,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: "layer-1".into(),
            name: "Layer".into(),
            visible: true,
            locked: false,
            blend_mode: BlendMode::Normal,
            start_ms: 0,
            end_ms: 0,
            opacity: 1.0,
            transform: Transform::default(),
            kind: LayerKind::Shape,
            source_id: None,
            audio_bindings: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum BlendMode {
    Normal,
    Screen,
    Add,
    Multiply,
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LayerKind {
    Video,
    Image,
    Audio,
    Text,
    Shape,
    PreComp,
    Adjustment,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Transform {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            scale: 1.0,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioBinding {
    pub parameter: String,
    pub band: u16,
    pub amount: f32,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MoodPalette {
    pub name: String,
    pub background: String,
    pub primary: String,
    pub secondary: String,
    pub accent: String,
    pub text: String,
    pub glow: String,
}

impl Default for MoodPalette {
    fn default() -> Self {
        Self {
            name: "Midnight Neon".into(),
            background: "#080A12".into(),
            primary: "#6C63FF".into(),
            secondary: "#00D4FF".into(),
            accent: "#FF4FD8".into(),
            text: "#FFFFFF".into(),
            glow: "#5F8CFF".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuickMetadata {
    pub song_title: String,
    pub artist_or_channel: String,
    pub title_layout: TitleLayout,
    pub background_media: Option<String>,
    pub logo: Option<String>,
}

impl Default for QuickMetadata {
    fn default() -> Self {
        Self {
            song_title: String::new(),
            artist_or_channel: String::new(),
            title_layout: TitleLayout::Center,
            background_media: None,
            logo: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TitleLayout {
    Center,
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioSettings {
    pub track: Option<String>,
    pub enabled: bool,
    pub eq_enabled: bool,
    pub eq_bands: Vec<BiquadBand>,
    pub eq_mode: EqApplicationMode,
    pub master_gain_db: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            track: None,
            enabled: true,
            eq_enabled: false,
            eq_bands: Vec::new(),
            eq_mode: EqApplicationMode::Global,
            master_gain_db: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BiquadBand {
    pub frequency_hz: f32,
    pub gain_db: f32,
    pub q: f32,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EqApplicationMode {
    Global,
    Track,
    Master,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LyricDocument {
    pub source_format: LyricFormat,
    pub source: Option<String>,
    pub lines: Vec<LyricLine>,
    pub animation: LyricAnimationConfig,
    pub text_material: TextMaterial,
}

impl Default for LyricDocument {
    fn default() -> Self {
        Self {
            source_format: LyricFormat::EnhancedLrc,
            source: None,
            lines: Vec::new(),
            animation: LyricAnimationConfig::default(),
            text_material: TextMaterial::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LyricFormat {
    EnhancedLrc,
    Srt,
    PlainText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub id: String,
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LyricWord {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
    pub progress: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LyricAnimationConfig {
    pub in_animation: LyricAnimation,
    pub out_animation: LyricAnimation,
    pub loop_animation: LyricAnimation,
}

impl Default for LyricAnimationConfig {
    fn default() -> Self {
        Self {
            in_animation: LyricAnimation::Fade,
            out_animation: LyricAnimation::Fade,
            loop_animation: LyricAnimation::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LyricAnimation {
    None,
    Fade,
    Slide,
    Scale,
    Typewriter,
    Wave,
    Glow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TextMaterial {
    pub font_family: String,
    pub font_size_px: f32,
    pub color: String,
    pub weight: u16,
    pub glow_intensity: f32,
    pub extrusion_depth: f32,
}

impl Default for TextMaterial {
    fn default() -> Self {
        Self {
            font_family: "Inter".into(),
            font_size_px: 64.0,
            color: "#FFFFFF".into(),
            weight: 600,
            glow_intensity: 0.4,
            extrusion_depth: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TransitionClip {
    pub id: String,
    pub from_layer_id: String,
    pub to_layer_id: String,
    pub transition: TransitionKind,
    pub start_ms: u32,
    pub end_ms: u32,
    pub duration_ms: u32,
    pub intensity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TransitionKind {
    Cut,
    Dissolve,
    Wipe,
    Zoom,
    Glitch,
    Morph,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportConfig {
    pub aspect_ratio: AspectRatio,
    pub resolution: Resolution,
    pub fps: u32,
    pub codec: VideoCodec,
    pub output_path: Option<String>,
    pub include_audio: bool,
    pub bitrate_kbps: u32,
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            aspect_ratio: AspectRatio::Landscape16x9,
            resolution: Resolution::FullHd1080p,
            fps: 60,
            codec: VideoCodec::H264,
            output_path: None,
            include_audio: true,
            bitrate_kbps: 16_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AspectRatio {
    Landscape16x9,
    Portrait9x16,
    Square1x1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Resolution {
    Hd720p,
    FullHd1080p,
    Qhd1440p,
    Uhd4K,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum VideoCodec {
    H264,
    Hevc,
    ProRes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
    pub fn serialization(message: impl Into<String>) -> Self {
        Self::new("serialization", message)
    }
    pub fn deserialization(message: impl Into<String>) -> Self {
        Self::new("deserialization", message)
    }
    pub fn validation(message: impl Into<String>) -> Self {
        Self::new("validation", message)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for AppError {}
