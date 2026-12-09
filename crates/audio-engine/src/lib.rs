//! Canonical audio decoding, deterministic offline analysis and lock-free playback.

pub mod analysis;
pub mod clock;
pub mod capture;
pub mod decode;
pub mod filters;
pub mod playback;
pub mod source;

pub use analysis::{
    AnalysisConfig, AudioFrame, AudioFrameTable, WaveformLevel, WaveformPeak, WaveformPeaks,
};
pub use clock::MasterClock;
pub use capture::{CaptureEngine, CaptureSource};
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
}

impl PreparedTrack {
    pub fn new(track: LoadedTrack, settings: &AudioSettings) -> Result<Self, AppError> {
        let mut left = filters::EqChain::from_settings(settings, SAMPLE_RATE as f32)
            .map_err(|error| AppError::new("audio_eq", error))?;
        let mut right = left.clone();
        let mut analysis_audio = track.audio.clone();
        if settings.eq_enabled {
            for frame in analysis_audio.samples.chunks_exact_mut(CHANNELS) {
                frame[0] = left.process_sample(frame[0]);
                frame[1] = right.process_sample(frame[1]);
            }
        }
        let (frame_table, waveform) = rayon::join(
            || AudioFrameTable::compute(&analysis_audio),
            || WaveformPeaks::compute(&track.audio),
        );
        Ok(Self {
            track,
            frame_table: frame_table?,
            waveform: waveform?,
        })
    }
}
