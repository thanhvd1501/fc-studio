//! Global GPU uniforms shared by every pass of the render graph.
//!
//! One upload per frame keeps the render graph deterministic: every value is
//! derived from the frame index, never from a wall clock.

use bytemuck::{Pod, Zeroable};
use project_schema::{AppError, MoodPalette, Transform};

/// Number of spectrum bands carried by the audio storage buffer.
pub const SPECTRUM_BAND_COUNT: usize = 256;

/// Beat metrics packed next to the spectrum bands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BeatMetrics {
    pub sub_bass: f32,
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    pub rms: f32,
    pub onset: f32,
}

/// Deterministic per-frame time state. `time_ms` is supplied by the caller so
/// preview and export evaluate the same frame identically.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct TimeUniform {
    pub time_ms: f32,
    pub delta_ms: f32,
    pub frame_index: u32,
    pub aspect_ratio: f32,
}

/// Layer transform uploaded to the GPU. Rotation is stored in radians.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct TransformUniform {
    pub translation: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub opacity: f32,
}

impl Default for TransformUniform {
    fn default() -> Self {
        Self {
            translation: [0.0, 0.0],
            scale: [1.0, 1.0],
            rotation: 0.0,
            opacity: 1.0,
        }
    }
}

impl TransformUniform {
    /// Build the GPU transform from the schema transform plus layer opacity.
    ///
    /// `rotation` in the schema is expressed in degrees.
    pub fn from_schema(transform: &Transform, opacity: f32) -> Self {
        let opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let scale = if transform.scale.is_finite() && transform.scale != 0.0 {
            transform.scale
        } else {
            1.0
        };
        Self {
            translation: [
                if transform.x.is_finite() {
                    transform.x
                } else {
                    0.0
                },
                if transform.y.is_finite() {
                    transform.y
                } else {
                    0.0
                },
            ],
            scale: [scale, scale],
            rotation: if transform.rotation.is_finite() {
                transform.rotation.to_radians()
            } else {
                0.0
            },
            opacity,
        }
    }
}

/// Mood palette uploaded as linear RGBA values.
///
/// Palette entries are authored as sRGB hex strings; they are converted to
/// linear light once per frame so shaders can additively mix them in the
/// linear working space.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct MoodPaletteUniform {
    pub background: [f32; 4],
    pub primary: [f32; 4],
    pub secondary: [f32; 4],
    pub accent: [f32; 4],
    pub text: [f32; 4],
    pub glow: [f32; 4],
}

impl Default for MoodPaletteUniform {
    fn default() -> Self {
        Self {
            background: [0.0, 0.0, 0.0, 1.0],
            primary: [1.0, 1.0, 1.0, 1.0],
            secondary: [1.0, 1.0, 1.0, 1.0],
            accent: [1.0, 1.0, 1.0, 1.0],
            text: [1.0, 1.0, 1.0, 1.0],
            glow: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl MoodPaletteUniform {
    pub fn from_schema(palette: &MoodPalette) -> Self {
        Self {
            background: srgb_hex_to_linear(&palette.background),
            primary: srgb_hex_to_linear(&palette.primary),
            secondary: srgb_hex_to_linear(&palette.secondary),
            accent: srgb_hex_to_linear(&palette.accent),
            text: srgb_hex_to_linear(&palette.text),
            glow: srgb_hex_to_linear(&palette.glow),
        }
    }
}

/// The complete set of globals uploaded once per frame.
#[derive(Debug, Clone, PartialEq)]
pub struct GlobalUniforms {
    pub time: TimeUniform,
    pub palette: MoodPaletteUniform,
    /// `SPECTRUM_BAND_COUNT` band energies followed by one beat-metric block.
    pub spectrum: Vec<f32>,
    pub beat: BeatMetrics,
}

impl Default for GlobalUniforms {
    fn default() -> Self {
        Self {
            time: TimeUniform {
                time_ms: 0.0,
                delta_ms: 0.0,
                frame_index: 0,
                aspect_ratio: 16.0 / 9.0,
            },
            palette: MoodPaletteUniform::default(),
            spectrum: vec![0.0; SPECTRUM_BAND_COUNT],
            beat: BeatMetrics::default(),
        }
    }
}

impl GlobalUniforms {
    /// Assemble the globals for a frame from the deterministic audio table.
    ///
    /// The frame index selects the audio frame, so preview and export read the
    /// exact same spectrum for the same timeline position.
    pub fn for_frame(
        palette: &MoodPalette,
        frame_index: u32,
        time_ms: f32,
        aspect_ratio: f32,
        spectrum: Option<&[f32]>,
        beat: BeatMetrics,
    ) -> Self {
        let mut bands = vec![0.0_f32; SPECTRUM_BAND_COUNT];
        if let Some(values) = spectrum.filter(|values| !values.is_empty()) {
            // Tables can have 128–256 bands. Map both endpoints onto the full
            // GPU axis instead of filling the remaining high frequencies with 0.
            let last = values.len() - 1;
            let read = |i: usize| {
                let v = values[i];
                if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.0
                }
            };
            for (i, slot) in bands.iter_mut().enumerate() {
                let x = (i * last) as f32 / (SPECTRUM_BAND_COUNT - 1) as f32;
                let lo = x as usize;
                let a = read(lo);
                *slot = a + x.fract() * (read((lo + 1).min(last)) - a);
            }
        }
        Self {
            time: TimeUniform {
                time_ms: if time_ms.is_finite() { time_ms } else { 0.0 },
                delta_ms: 0.0,
                frame_index,
                aspect_ratio: if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
                    aspect_ratio
                } else {
                    16.0 / 9.0
                },
            },
            palette: MoodPaletteUniform::from_schema(palette),
            spectrum: bands,
            beat,
        }
    }

    /// Low-mid (250–800 Hz) and high-mid (800–2000 Hz) alongside the existing
    /// sub, bass and high meters. Inverse of spectrum_ranges on the 256-wide
    /// GPU axis: round(256 * ln((Hz + 250) / 270) / ln(75)). Compute once
    /// per frame over the smoothed bins, never in a per-pixel shader loop.
    pub(crate) fn mid_peaks(&self) -> [f32; 2] {
        let peak = |bins| {
            self.spectrum.get(bins).unwrap_or(&[] as &[f32])
                .iter().copied().fold(0.0, f32::max)
        };
        [peak(37..81), peak(81..126)]
    }

    /// Byte layout of the spectrum storage buffer: bands then beat metrics.
    pub fn spectrum_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity((SPECTRUM_BAND_COUNT + 6) * 4);
        for index in 0..SPECTRUM_BAND_COUNT {
            let value = self.spectrum.get(index).copied().unwrap_or_default();
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in [
            self.beat.sub_bass,
            self.beat.bass,
            self.beat.mid,
            self.beat.high,
            self.beat.rms,
            self.beat.onset,
        ] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }
}

/// Parse an `#RRGGBB` or `#RRGGBBAA` string into linear-light RGBA.
///
/// Malformed values fall back to opaque white so a bad palette entry can
/// never produce NaNs in the render graph.
pub fn srgb_hex_to_linear(value: &str) -> [f32; 4] {
    parse_palette_color(value).unwrap_or([1.0; 4])
}

/// The sRGB electro-optical transfer function, inverted for linear light.
pub fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// Parse a CSS-like hex colour into the linear RGBA used by the shaders.
pub fn parse_palette_color(value: &str) -> Result<[f32; 4], AppError> {
    let trimmed = value.trim().trim_start_matches('#');
    if !trimmed.is_ascii() || (trimmed.len() != 6 && trimmed.len() != 8) {
        return Err(AppError::validation(format!(
            "palette colour '{value}' must be #RRGGBB or #RRGGBBAA"
        )));
    }
    let mut channels = [1.0_f32; 4];
    for (index, slot) in channels.iter_mut().take(trimmed.len() / 2).enumerate() {
        let start = index * 2;
        let end = start + 2;
        let byte = u8::from_str_radix(&trimmed[start..end], 16).map_err(|_| {
            AppError::validation(format!(
                "palette colour '{value}' contains invalid hex digits"
            ))
        })?;
        *slot = byte as f32 / 255.0;
    }
    Ok([
        srgb_to_linear(channels[0]),
        srgb_to_linear(channels[1]),
        srgb_to_linear(channels[2]),
        channels[3],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_convert_to_linear_light() {
        let white = parse_palette_color("#FFFFFF").expect("white");
        assert!((white[0] - 1.0).abs() < 1e-5);
        let black = parse_palette_color("#000000").expect("black");
        assert!(black[0].abs() < 1e-6);
        let mid = parse_palette_color("#808080").expect("mid grey");
        assert!(mid[0] > 0.2 && mid[0] < 0.25);
    }

    #[test]
    fn malformed_colors_are_rejected_or_defaulted() {
        assert!(parse_palette_color("#12345").is_err());
        assert!(parse_palette_color("nope").is_err());
        let fallback = srgb_hex_to_linear("nope");
        assert_eq!(fallback, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn sparse_tables_reach_the_last_gpu_band() {
        let mut spectrum = vec![0.0; 128];
        spectrum[0] = 0.7;
        spectrum[127] = 1.0;
        let globals = GlobalUniforms::for_frame(
            &MoodPalette::default(),
            0,
            0.0,
            1.0,
            Some(&spectrum),
            BeatMetrics::default(),
        );
        assert_eq!(globals.spectrum[0], 0.7);
        assert!((0.49..0.51).contains(&globals.spectrum[254]));
        assert_eq!(globals.spectrum[255], 1.0);
        assert_eq!(globals.spectrum[127], 0.0);
    }

    #[test]
    fn spectrum_bytes_carry_bands_then_beat_metrics() {
        let mut uniforms = GlobalUniforms::default();
        uniforms.spectrum[0] = 0.5;
        uniforms.beat.onset = 0.25;
        let bytes = uniforms.spectrum_bytes();
        assert_eq!(bytes.len(), (SPECTRUM_BAND_COUNT + 6) * 4);
        assert_eq!(
            f32::from_le_bytes(bytes[0..4].try_into().expect("band")),
            0.5
        );
        let onset_offset = SPECTRUM_BAND_COUNT * 4 + 5 * 4;
        assert_eq!(
            f32::from_le_bytes(
                bytes[onset_offset..onset_offset + 4]
                    .try_into()
                    .expect("onset")
            ),
            0.25
        );
    }

    #[test]
    fn transform_uniform_uses_degrees_and_clamps_opacity() {
        let transform = Transform {
            scale: 2.0,
            x: 10.0,
            y: -20.0,
            rotation: 90.0,
        };
        let uniform = TransformUniform::from_schema(&transform, 3.0);
        assert_eq!(uniform.opacity, 1.0);
        assert!((uniform.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert_eq!(uniform.scale, [2.0, 2.0]);
    }
}
