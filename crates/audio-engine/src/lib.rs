//! Canonical audio decoding, deterministic offline analysis and lock-free playback.

pub mod analysis;
pub mod automation;
pub mod capture;
pub mod clock;
pub mod decode;
pub mod dj;
pub mod filters;
pub mod playback;
pub mod source;

pub use analysis::{
    AnalysisConfig, AudioFrame, AudioFrameTable, WaveformLevel, WaveformPeak, WaveformPeaks,
};
pub use capture::{CaptureEngine, CaptureSource};
pub use clock::MasterClock;
pub use decode::{decode_bytes, decode_file};
pub use playback::PlaybackEngine;
pub use source::{load_file, load_url, LoadedTrack};

use project_schema::{AppError, AudioSettings};

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;

/// Owned interleaved L/R PCM. Construction validates the canonical format once,
/// so callbacks and analysis loops can safely index without per-sample checks.
#[derive(Debug, Clone)]
pub struct AudioBuffer {
    samples: Vec<f32>,
}

impl AudioBuffer {
    pub fn new(samples: Vec<f32>) -> Result<Self, AppError> {
        if samples.len() % CHANNELS != 0 || samples.iter().any(|sample| !sample.is_finite()) {
            return Err(AppError::validation(
                "PCM must contain finite interleaved stereo frames",
            ));
        }
        Ok(Self { samples })
    }
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }
    pub fn frames(&self) -> usize {
        self.samples.len() / CHANNELS
    }
    pub fn duration_ms(&self) -> u64 {
        (self.frames() as u128 * 1_000 / SAMPLE_RATE as u128) as u64
    }
    pub fn into_samples(self) -> Vec<f32> {
        self.samples
    }
}

/// Immutable caches belong to the loaded track and are shared by Preview/Export.
#[derive(Debug)]
pub struct PreparedTrack {
    pub track: LoadedTrack,
    pub frame_table: AudioFrameTable,
    pub waveform: WaveformPeaks,
    alternate_eq_table: Option<AudioFrameTable>,
    eq_enabled: bool,
}

impl AudioFrameTable {
    /// Return the alternate spectrum for enabled EQ bands.
    pub fn filtered(
        audio: &AudioBuffer,
        settings: &AudioSettings,
    ) -> Result<Option<Self>, AppError> {
        Self::filtered_samples(audio.samples(), settings)
    }

    /// Compute the same table from shared, validated canonical L/R PCM.
    pub fn filtered_samples(
        samples: &[f32],
        settings: &AudioSettings,
    ) -> Result<Option<Self>, AppError> {
        let mut left = filters::EqChain::from_settings(settings, SAMPLE_RATE as f32)
            .map_err(|error| AppError::new("audio_eq", error))?;
        if !settings
            .eq_bands
            .iter()
            .any(|band| band.enabled && band.gain_db != 0.0)
        {
            return Ok(None);
        }
        if samples.len() % CHANNELS != 0 {
            return Err(AppError::validation(
                "PCM must contain complete stereo frames",
            ));
        }
        left.set_enabled(true);
        let mut right = left.clone();
        let mut filtered = Vec::with_capacity(samples.len());
        for frame in samples.chunks_exact(CHANNELS) {
            filtered.push(left.process_sample(frame[0]));
            filtered.push(right.process_sample(frame[1]));
        }
        Self::compute(&AudioBuffer { samples: filtered }).map(Some)
    }
}

impl PreparedTrack {
    pub fn new(track: LoadedTrack, settings: &AudioSettings) -> Result<Self, AppError> {
        let (dry, waveform) = rayon::join(
            || AudioFrameTable::compute(&track.audio),
            || WaveformPeaks::compute(&track.audio),
        );
        let frame_table = dry?;
        let alternate_eq_table = AudioFrameTable::filtered(&track.audio, settings)?;
        let mut prepared = Self {
            track,
            frame_table,
            waveform: waveform?,
            alternate_eq_table,
            eq_enabled: false,
        };
        prepared.set_eq_enabled(settings.eq_enabled);
        Ok(prepared)
    }

    /// Switch both Preview and Export to the matching precomputed table.
    pub fn set_eq_enabled(&mut self, enabled: bool) {
        if self.eq_enabled != enabled {
            if let Some(alternate) = &mut self.alternate_eq_table {
                std::mem::swap(&mut self.frame_table, alternate);
            }
            self.eq_enabled = enabled;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_schema::BiquadBand;
    #[test]
    fn shared_analysis_skips_disabled_and_flat_bands() {
        let settings = AudioSettings {
            eq_bands: vec![
                BiquadBand {
                    frequency_hz: 440.0,
                    gain_db: 0.0,
                    q: 1.0,
                    enabled: true,
                },
                BiquadBand {
                    frequency_hz: 1900.0,
                    gain_db: 9.0,
                    q: 1.5,
                    enabled: false,
                },
            ],
            ..AudioSettings::default()
        };
        let source = [0.1f32, -0.1, -0.2, 0.2];
        assert!(AudioFrameTable::filtered_samples(&source, &settings)
            .unwrap()
            .is_none());
    }

    #[test]
    fn toggling_eq_restores_identical_analysis() {
        let audio = decode_bytes(decode::tests::wav(48000, 2, 4800), Some("wav")).unwrap();
        let dry = AudioFrameTable::compute(&audio).unwrap();
        let settings = AudioSettings {
            eq_enabled: true,
            eq_bands: vec![BiquadBand {
                frequency_hz: 440.0,
                gain_db: 9.0,
                q: 1.0,
                enabled: true,
            }],
            ..AudioSettings::default()
        };
        let mut prepared = PreparedTrack::new(
            LoadedTrack {
                audio,
                source: String::new(),
                lrc: None,
            },
            &settings,
        )
        .unwrap();
        assert_ne!(prepared.frame_table, dry);
        prepared.set_eq_enabled(false);
        assert_eq!(prepared.frame_table, dry);
    }
}

#[cfg(all(windows, test))]
mod wasapi_test;
