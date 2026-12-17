use crate::{SceneFx, TransitionStyle};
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
    #[serde(default)]
    pub scene_fx: Option<SceneFx>,
    #[serde(default)]
    pub depth_map: Option<DerivedAsset>,
    #[serde(default)]
    pub stems: Option<DerivedAsset>,
    #[serde(default)]
    pub layer_shader: Option<String>,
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
            scene_fx: None,
            depth_map: None,
            stems: None,
            layer_shader: None,
            quick_metadata: QuickMetadata::default(),
            audio_settings: AudioSettings::default(),
            lyric_document: LyricDocument::default(),
            transitions: Vec::new(),
            export_config: ExportConfig::default(),
        }
    }
}

fn unit() -> f32 {
    1.
}
impl Project {
    pub fn depth_path(&self) -> Option<&str> {
        if self.quick_metadata.active_loop_background().is_some() {
            return None;
        }
        self.depth_map
            .as_ref()
            .filter(|d| Some(&d.source) == self.quick_metadata.background_media.as_ref())
            .map(|d| d.path.as_str())
    }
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
        self.lyric_document.validate()?;
        if self.audio_settings.dj.is_some_and(|dj| dj.intensity > 100) {
            return Err(AppError::validation("DJ intensity must be 0-100%"));
        }
        if self.audio_settings.dj.and_then(|dj| dj.controls).is_some_and(|controls| !controls.valid()) {
            return Err(AppError::validation("DJ effect amounts must be 0-200%"));
        }
        if let Some(card) = &self.quick_metadata.title_card {
            card.validate()?;
        }
        for clip in [
            &self.quick_metadata.loop_background,
            &self.quick_metadata.loop_overlay,
        ]
        .into_iter()
        .flatten()
        {
            if clip.source.trim().is_empty()
                || clip.source.contains('\0')
                || !(0.1..=4.0).contains(&clip.scale)
                || !(0.0..=1.0).contains(&clip.opacity)
            {
                return Err(AppError::validation(
                    "Invalid looping video path, scale or opacity",
                ));
            }
        }
        if let Some(image) = &self.quick_metadata.center_image {
            if image.source.trim().is_empty() {
                return Err(AppError::validation("center image requires a source"));
            }
            if !(10..=100).contains(&image.size_percent) {
                return Err(AppError::validation("center image size must be 10–100%"));
            }
        }
        if self.layer_shader.as_ref().is_some_and(|s| s.len() > 65536) {
            return Err(AppError::validation("Shader exceeds 64 KiB"));
        }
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
        if let Some(fx) = &self.scene_fx {
            if !(0.05..=4.0).contains(&fx.scale)
                || !(0.0..=1.0).contains(&fx.opacity)
                || !(128..=144).contains(&fx.bars)
                || !fx
                    .position
                    .iter()
                    .chain([&fx.wind, &fx.pan, &fx.zoom, &fx.kick])
                    .all(|v| (-1.0..=1.0).contains(v))
            {
                return Err(AppError::validation("invalid visualizer settings"));
            }
        }
        for clip in &self.transitions {
            if let Some(style) = clip.style {
                if clip.start_ms >= clip.end_ms
                    || !style.angle.is_finite()
                    || !(1.0..=64.0).contains(&style.frequency)
                    || !(0.0..=1.0).contains(&clip.intensity)
                {
                    return Err(AppError::validation("invalid transition settings"));
                }
            }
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
                if layer.audio_bindings.len() > 32
                    || layer.audio_bindings.iter().any(|b| {
                        b.band >= 256
                            || b.min > b.max
                            || ![b.min, b.max, b.amount]
                                .iter()
                                .all(|x| x.is_finite() && x.abs() <= 10000.)
                            || b.attack > 2000
                            || b.release > 2000
                            || b.expression.as_ref().is_some_and(|s| s.len() > 512)
                    })
                {
                    return Err(AppError::validation(
                        "Invalid audio binding range or expression",
                    ));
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
pub struct DerivedAsset {
    pub source: String,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Signal {
    Band,
    Drums,
    Bass,
    Vocals,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioBinding {
    #[serde(default)]
    pub signal: Option<Signal>,
    #[serde(default)]
    pub min: f32,
    #[serde(default = "unit")]
    pub max: f32,
    #[serde(default)]
    pub attack: u16,
    #[serde(default)]
    pub release: u16,
    #[serde(default)]
    pub expression: Option<String>,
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
pub struct LoopVideo {
    pub source: String,
    pub enabled: bool,
    pub fit: VideoFit,
    pub scale: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum VideoFit {
    Cover,
    Contain,
    Stretch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuickMetadata {
    pub song_title: String,
    pub artist_or_channel: String,
    pub title_layout: TitleLayout,
    /// None preserves the pre-card title fallback on older projects.
    #[serde(default)]
    pub title_card: Option<TitleCard>,
    pub background_media: Option<String>,
    /// These two optional sources follow the whole song, never a stale clip end.
    /// Disabling the first restores the original still/video background.
    #[serde(default)]
    pub loop_background: Option<LoopVideo>,
    #[serde(default)]
    pub loop_overlay: Option<LoopVideo>,
    // Legacy image backgrounds used stretch; new explicit selections can use cover.
    #[serde(default)]
    pub background_cover: bool,
    /// Only backgrounds supplied by a master follow subsequent preset changes.
    /// An explicit photo/video choice always takes priority, even after a reload.
    #[serde(default)]
    pub preset_background: bool,
    #[serde(default)]
    pub center_image: Option<CenterImage>,
    pub logo: Option<String>,
}

impl QuickMetadata {
    pub fn active_loop_background(&self) -> Option<&LoopVideo> {
        self.loop_background.as_ref().filter(|c| c.enabled)
    }

    pub fn active_loop_overlay(&self) -> Option<&LoopVideo> {
        self.loop_overlay
            .as_ref()
            .filter(|c| c.enabled && c.opacity > 0.0)
    }

    pub fn active_background_path(&self) -> Option<&str> {
        self.active_loop_background()
            .map(|c| c.source.as_str())
            .or(self.background_media.as_deref())
    }
}

impl Default for QuickMetadata {
    fn default() -> Self {
        Self {
            song_title: String::new(),
            artist_or_channel: String::new(),
            title_layout: TitleLayout::Center,
            title_card: None,
            background_media: None,
            loop_background: None,
            loop_overlay: None,
            background_cover: false,
            preset_background: false,
            center_image: None,
            logo: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TitleAlign {
    Left,
    Center,
    Right,
}

/// Box centre and extent in percent of the canvas. Sizes are maxima, not
/// minimums: the shaper can shrink a long name to fit the assigned box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TitleStyle {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub font_size_px: f32,
    pub weight: u16,
    pub font_family: String,
    pub color: String,
    pub align: TitleAlign,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TitleQuote {
    pub text: String,
    pub style: TitleStyle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TitleCard {
    pub enabled: bool,
    pub template_id: String,
    pub title: TitleStyle,
    pub artist: TitleStyle,
    pub quotes: Vec<TitleQuote>,
}

impl TitleCard {
    fn validate(&self) -> Result<(), AppError> {
        if self.quotes.len() > 6 || self.quotes.iter().any(|q| q.text.chars().count() > 512) {
            return Err(AppError::validation("Use up to six quotes of 512 characters each"));
        }
        for style in [&self.title, &self.artist]
            .into_iter()
            .chain(self.quotes.iter().map(|q| &q.style))
        {
            if !(0.0..=100.0).contains(&style.x)
                || !(0.0..=100.0).contains(&style.y)
                || !(1.0..=100.0).contains(&style.width)
                || !(1.0..=100.0).contains(&style.height)
                || !(8.0..=512.0).contains(&style.font_size_px)
                || !(100..=1000).contains(&style.weight)
                || style.font_family.trim().is_empty()
                || style.color.len() != 7
                || !style.color.starts_with('#')
                || !style.color[1..].bytes().all(|c| c.is_ascii_hexdigit())
            {
                return Err(AppError::validation("Invalid title box or typography"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CenterImage {
    pub source: String,
    pub shape: CenterImageShape,
    /// Side length (or diameter) as a percentage of the shorter frame side.
    #[serde(default = "default_center_size")]
    pub size_percent: u8,
}

fn default_center_size() -> u8 {
    58 // Original fixed tile size for existing projects.
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CenterImageShape {
    Square,
    #[default]
    RoundedSquare,
    Circle,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dj: Option<DjSettings>,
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
            dj: None,
        }
    }
}

impl AudioSettings {
    /// The independently bypassable DJ processor never changes the PCM length.
    pub fn active_dj(&self) -> Option<DjSettings> {
        self.dj.filter(|dj| dj.enabled && dj.intensity != 0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DjSettings {
    pub enabled: bool,
    pub style: DjStyle,
    pub intensity: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<DjControls>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct DjControls {
    pub bass: u8,
    pub drive: u8,
    pub pump: u8,
    pub echo: u8,
    pub level_match: bool,
}

impl Default for DjControls {
    fn default() -> Self {
        Self { bass: 100, drive: 100, pump: 100, echo: 100, level_match: false }
    }
}

impl DjControls {
    pub fn valid(self) -> bool {
        [self.bass, self.drive, self.pump, self.echo].into_iter().all(|amount| amount <= 200)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DjStyle {
    Club,
    Nonstop,
    Festival,
    BassRoom,
    AfterHours,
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
    #[serde(default)]
    pub settings: TextSettings,
    pub source_format: LyricFormat,
    pub source: Option<String>,
    pub lines: Vec<LyricLine>,
    pub animation: LyricAnimationConfig,
    pub text_material: TextMaterial,
}

impl Default for LyricDocument {
    fn default() -> Self {
        Self {
            settings: TextSettings::default(),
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
    Lrc,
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
    #[serde(default)]
    pub style: Option<TransitionStyle>,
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
    #[serde(default)]
    pub lossless_audio: bool,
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
            lossless_audio: false,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct TextSettings {
    pub karaoke: bool,
    pub in_ms: u32,
    pub out_ms: u32,
    pub loop_ms: u32,
    pub beat_sync: bool,
    pub preset: u32,
    pub font_files: Vec<String>,
}
impl Default for TextSettings {
    fn default() -> Self {
        Self {
            karaoke: true,
            in_ms: 550,
            out_ms: 550,
            loop_ms: 1500,
            beat_sync: false,
            preset: 0,
            font_files: Vec::new(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FontEntry {
    pub family: String,
    pub category: String,
}

impl LyricLine {
    /// UTF-8 byte ranges, accepting legacy word records with omitted spaces.
    pub fn word_ranges(&self) -> Result<Vec<(usize, usize)>, AppError> {
        let mut ranges = Vec::new();
        let mut cursor = 0;
        for word in &self.words {
            if word.text.is_empty() {
                return Err(AppError::validation("Empty lyric word"));
            }
            let relative = self.text[cursor..]
                .find(&word.text)
                .ok_or_else(|| AppError::validation("Word text does not match lyric line"))?;
            let start = cursor + relative;
            if !self.text[cursor..start].trim().is_empty() {
                return Err(AppError::validation("Unmatched lyric text"));
            }
            cursor = start + word.text.len();
            ranges.push((start, cursor));
        }
        if !self.words.is_empty() && !self.text[cursor..].trim().is_empty() {
            return Err(AppError::validation("Unmatched lyric text"));
        }
        Ok(ranges)
    }
}
impl LyricDocument {
    pub fn validate(&self) -> Result<(), AppError> {
        let fail = |s: &str| AppError::validation(s);
        if self.settings.loop_ms == 0 || self.settings.preset > 7 {
            return Err(fail("Invalid text animation settings"));
        }
        let m = &self.text_material;
        if !(8.0..=512.0).contains(&m.font_size_px)
            || !(0.0..=3.0).contains(&m.glow_intensity)
            || !(0.0..=1.0).contains(&m.extrusion_depth)
            || !(100..=1000).contains(&m.weight)
        {
            return Err(fail("Invalid text material"));
        }
        if m.color.len() != 7
            || !m.color.starts_with('#')
            || u32::from_str_radix(&m.color[1..], 16).is_err()
        {
            return Err(fail("Text color must be #RRGGBB"));
        }
        let mut ids = std::collections::HashSet::new();
        for line in &self.lines {
            if line.id.is_empty() || !ids.insert(&line.id) || line.start_ms >= line.end_ms {
                return Err(fail("Lyric lines need unique IDs and end after start"));
            }
            let mut previous = line.start_ms;
            for word in &line.words {
                if word.start_ms < previous
                    || word.end_ms <= word.start_ms
                    || word.end_ms > line.end_ms
                {
                    return Err(fail("Word timings must be ordered inside the line"));
                }
                previous = word.end_ms;
            }
            line.word_ranges()?;
        }
        Ok(())
    }
}
