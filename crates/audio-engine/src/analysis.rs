//! Deterministic, offline audio analysis shared by preview and export.
//!
//! The analyser deliberately does not consult a wall clock.  Every frame is
//! addressed by its integer index at 60 fps and every FFT window is zero padded
//! in exactly the same way.  This makes a frame computed for a preview byte for
//! byte comparable with the frame used by the exporter.

use project_schema::AppError;
use rayon::prelude::*;
use rustfft::{num_complex::Complex, FftPlanner};

use crate::{AudioBuffer, CHANNELS, SAMPLE_RATE};

pub const ANALYSIS_FPS: u32 = 60;
pub const DEFAULT_FFT_SIZE: usize = 2048;
pub const DEFAULT_BAND_COUNT: usize = 128;
pub const MIN_BAND_COUNT: usize = 128;
pub const MAX_BAND_COUNT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnalysisConfig {
    pub fps: u32,
    pub fft_size: usize,
    pub band_count: usize,
    /// Time constant used when a band rises, in milliseconds.
    pub attack_ms: f32,
    /// Time constant used when a band falls, in milliseconds.
    pub release_ms: f32,
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            fps: ANALYSIS_FPS,
            fft_size: DEFAULT_FFT_SIZE,
            band_count: DEFAULT_BAND_COUNT,
            attack_ms: 8.0,
            release_ms: 90.0,
        }
    }
}

impl AnalysisConfig {
    pub fn validate(self) -> Result<Self, AppError> {
        if self.fps == 0 {
            return Err(AppError::validation(
                "audio analysis fps must be greater than zero",
            ));
        }
        if self.fft_size < 64 || !self.fft_size.is_power_of_two() {
            return Err(AppError::validation(
                "fft_size must be a power of two of at least 64",
            ));
        }
        if !(MIN_BAND_COUNT..=MAX_BAND_COUNT).contains(&self.band_count) {
            return Err(AppError::validation(
                "band_count must be between 128 and 256",
            ));
        }
        if !self.attack_ms.is_finite()
            || self.attack_ms <= 0.0
            || !self.release_ms.is_finite()
            || self.release_ms <= 0.0
        {
            return Err(AppError::validation(
                "attack_ms and release_ms must be finite and greater than zero",
            ));
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioFrame {
    pub frame_index: usize,
    pub bands: Vec<f32>,
    pub sub_bass: f32,
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    pub rms: f32,
    pub beat_onset: f32,
}

impl AudioFrame {
    pub fn band(&self, index: usize) -> Option<f32> {
        self.bands.get(index).copied()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioFrameTable {
    pub fps: u32,
    pub sample_rate: u32,
    pub fft_size: usize,
    pub band_count: usize,
    pub frames: Vec<AudioFrame>,
}

impl AudioFrameTable {
    pub fn compute(audio: &AudioBuffer) -> Result<Self, AppError> {
        Self::compute_with_config(audio, AnalysisConfig::default())
    }

    pub fn compute_with_config(
        audio: &AudioBuffer,
        config: AnalysisConfig,
    ) -> Result<Self, AppError> {
        let config = config.validate()?;
        let samples = audio.samples();

        let total_frames = if samples.is_empty() {
            0
        } else {
            (audio.frames() as u128 * config.fps as u128).div_ceil(SAMPLE_RATE as u128) as usize
        };

        // FFT plans are immutable and Send + Sync.  One plan can therefore be
        // used by all rayon workers while each worker owns its scratch buffer.
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(config.fft_size);
        let hann: Vec<_> = (0..config.fft_size)
            .map(|i| {
                0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (config.fft_size - 1) as f32).cos()
            })
            .collect();
        let raw: Vec<RawFrame> = (0..total_frames)
            .into_par_iter()
            .map_init(
                || {
                    (
                        vec![Complex::default(); config.fft_size],
                        vec![Complex::default(); fft.get_inplace_scratch_len()],
                    )
                },
                |(input, scratch), frame_index| {
                    let offset = |index: usize| {
                        ((index as u128 * SAMPLE_RATE as u128 / config.fps as u128) as usize)
                            .min(audio.frames())
                    };
                    let start = offset(frame_index);
                    let end = offset(frame_index + 1);
                    raw_frame(
                        &samples[start * CHANNELS..],
                        end - start,
                        config,
                        fft.as_ref(),
                        &hann,
                        input,
                        scratch,
                    )
                },
            )
            .collect();

        // Attack/release smoothing is intentionally the only sequential part:
        // its previous value is part of the deterministic frame definition.
        let mut previous_bands = vec![0.0_f32; config.band_count];
        let attack = smoothing_alpha(config.attack_ms, config.fps);
        let release = smoothing_alpha(config.release_ms, config.fps);
        let mut groups = [0.0; 4];
        let mut previous_rms = 0.0_f32;
        let mut frames = Vec::with_capacity(raw.len());
        for (frame_index, mut source) in raw.into_iter().enumerate() {
            let mut flux = 0.0;
            for (value, previous) in source.bands.iter_mut().zip(previous_bands.iter_mut()) {
                let alpha = if *value >= *previous { attack } else { release };
                *value = clamp01(*previous + alpha * (*value - *previous));
                flux += (*value - *previous).max(0.0);
                *previous = *value;
            }
            let onset = clamp01(
                (source.rms - previous_rms).max(0.0) * 5.0 + flux / config.band_count as f32 * 0.35,
            );
            previous_rms = source.rms;
            for (prev, current) in groups.iter_mut().zip(source.groups) {
                let alpha = if current >= *prev { attack } else { release };
                *prev += alpha * (current - *prev);
            }
            frames.push(AudioFrame {
                frame_index,
                sub_bass: groups[0],
                bass: groups[1],
                mid: groups[2],
                high: groups[3],
                bands: source.bands,
                rms: clamp01(source.rms),
                beat_onset: onset,
            });
        }
        Ok(Self {
            fps: config.fps,
            sample_rate: SAMPLE_RATE,
            fft_size: config.fft_size,
            band_count: config.band_count,
            frames,
        })
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
    pub fn frame(&self, index: usize) -> Option<&AudioFrame> {
        self.frames.get(index)
    }
    pub fn get(&self, index: usize) -> Option<&AudioFrame> {
        self.frame(index)
    }
    pub fn at(&self, index: usize) -> Option<&AudioFrame> {
        self.frame(index)
    }
    pub fn frame_for_time_ms(&self, time_ms: u64) -> Option<&AudioFrame> {
        let index = time_ms.saturating_mul(self.fps as u64) / 1_000;
        self.frame(index as usize)
    }
    pub fn frame_index_for_time_ms(&self, time_ms: u64) -> usize {
        (time_ms.saturating_mul(self.fps as u64) / 1_000) as usize
    }
}

#[derive(Debug, Clone)]
struct RawFrame {
    bands: Vec<f32>,
    rms: f32,
    groups: [f32; 4],
}

fn raw_frame(
    samples: &[f32],
    hop: usize,
    config: AnalysisConfig,
    fft: &dyn rustfft::Fft<f32>,
    hann: &[f32],
    input: &mut [Complex<f32>],
    scratch: &mut [Complex<f32>],
) -> RawFrame {
    let available = (samples.len() / CHANNELS).min(input.len());
    for ((dest, weight), frame) in input[..available]
        .iter_mut()
        .zip(hann)
        .zip(samples.chunks_exact(CHANNELS))
    {
        *dest = Complex::new((0.5 * frame[0] + 0.5 * frame[1]) * weight, 0.0);
    }
    input[available..].fill(Complex::default());
    let rms_samples = &samples[..hop * CHANNELS];
    let rms = if rms_samples.is_empty() {
        0.0
    } else {
        clamp01((rms_samples.iter().map(|x| x * x).sum::<f32>() / rms_samples.len() as f32).sqrt())
    };
    fft.process_with_scratch(input, scratch);
    let positive = input.len() / 2;
    let scale = 2.0 / input.len() as f32;
    for bin in &mut input[..positive] {
        let magnitude = bin.norm() * scale;
        bin.re = magnitude / (1.0 + magnitude);
    }
    let mean = |start: usize, end: usize| {
        if end <= start {
            0.0
        } else {
            input[start..end].iter().map(|x| x.re).sum::<f32>() / (end - start) as f32
        }
    };
    let bin_at = |hz: usize| {
        (hz * config.fft_size)
            .div_ceil(SAMPLE_RATE as usize)
            .min(positive)
    };
    let groups = [
        mean(0, bin_at(60)),
        mean(bin_at(60), bin_at(250)),
        mean(bin_at(250), bin_at(2000)),
        mean(bin_at(2000), positive),
    ];
    let bands = (0..config.band_count)
        .map(|band| {
            let start = band * positive / config.band_count;
            mean(
                start,
                ((band + 1) * positive / config.band_count).max(start + 1),
            )
        })
        .collect();
    RawFrame { bands, rms, groups }
}

fn smoothing_alpha(time_ms: f32, fps: u32) -> f32 {
    let samples = (time_ms * fps as f32 / 1_000.0).max(0.000_1);
    clamp01(1.0 - (-1.0 / samples).exp())
}

fn clamp01(value: f32) -> f32 {
    if !value.is_finite() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveformPeak {
    pub min: f32,
    pub max: f32,
    pub rms: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WaveformLevel {
    /// Number of bins requested for this zoom level.
    pub bin_count: usize,
    pub samples_per_bin: usize,
    pub peaks: Vec<WaveformPeak>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WaveformPeaks {
    pub levels: Vec<WaveformLevel>,
}

impl WaveformPeaks {
    pub fn compute(audio: &AudioBuffer) -> Result<Self, AppError> {
        Self::compute_with_levels(audio, &[256, 1_024, 4_096, 16_384])
    }

    pub fn from_audio(audio: &AudioBuffer) -> Result<Self, AppError> {
        Self::compute(audio)
    }

    pub fn compute_with_levels(
        audio: &AudioBuffer,
        requested_bins: &[usize],
    ) -> Result<Self, AppError> {
        if requested_bins.is_empty() {
            return Err(AppError::validation(
                "at least one waveform zoom level is required",
            ));
        }
        if requested_bins.iter().any(|bins| *bins == 0) {
            return Err(AppError::validation(
                "waveform zoom bin count must be greater than zero",
            ));
        }
        let frame_count = audio.frames();
        let samples = audio.samples();
        let levels = requested_bins
            .par_iter()
            .map(|requested| {
                let bin_count = (*requested).min(frame_count.max(1));
                let mut peaks = Vec::with_capacity(bin_count);
                for bin in 0..bin_count {
                    let start = bin * frame_count / bin_count;
                    let end = ((bin + 1) * frame_count / bin_count)
                        .max(start + 1)
                        .min(frame_count);
                    let mut min = 1.0_f32;
                    let mut max = -1.0_f32;
                    let mut sum_sq = 0.0_f32;
                    let mut count = 0usize;
                    for frame in start..end {
                        for channel in 0..CHANNELS {
                            if let Some(sample) = samples.get(frame * CHANNELS + channel).copied() {
                                let sample = if sample.is_finite() {
                                    sample.clamp(-1.0, 1.0)
                                } else {
                                    0.0
                                };
                                min = min.min(sample);
                                max = max.max(sample);
                                sum_sq += sample * sample;
                                count += 1;
                            }
                        }
                    }
                    if count == 0 {
                        min = 0.0;
                        max = 0.0;
                    }
                    peaks.push(WaveformPeak {
                        min,
                        max,
                        rms: if count == 0 {
                            0.0
                        } else {
                            (sum_sq / count as f32).sqrt().clamp(0.0, 1.0)
                        },
                    });
                }
                WaveformLevel {
                    bin_count,
                    samples_per_bin: (frame_count + bin_count.saturating_sub(1)) / bin_count.max(1),
                    peaks,
                }
            })
            .collect();
        Ok(Self { levels })
    }

    pub fn level(&self, index: usize) -> Option<&WaveformLevel> {
        self.levels.get(index)
    }
}

/// Convenience names used by callers that treat pre-computation as a service.
pub fn precompute_audio_frames(
    audio: &AudioBuffer,
    config: AnalysisConfig,
) -> Result<AudioFrameTable, AppError> {
    AudioFrameTable::compute_with_config(audio, config)
}

pub fn compute_waveform_peaks(audio: &AudioBuffer) -> Result<WaveformPeaks, AppError> {
    WaveformPeaks::compute(audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(samples: Vec<f32>) -> AudioBuffer {
        AudioBuffer::new(samples).expect("test buffer")
    }

    #[test]
    fn frame_table_is_deterministic_for_preview_and_export() {
        let samples = (0..48_000)
            .flat_map(|i| {
                let v = (i as f32 * 0.01).sin() * 0.5;
                [v, v]
            })
            .collect();
        let audio = buffer(samples);
        let a = AudioFrameTable::compute(&audio).expect("analysis");
        let b = AudioFrameTable::compute(&audio).expect("analysis");
        assert_eq!(a, b);
        for index in 0..a.len() {
            let ms = (index as u64 * 1000).div_ceil(60);
            assert_eq!(a.frame_for_time_ms(ms), b.frame(index));
        }
        assert!(a.frames.iter().any(|f| f.sub_bass > 0.0));
    }

    #[test]
    fn transient_has_onset_and_values_are_bounded() {
        let mut samples = vec![0.0; SAMPLE_RATE as usize * CHANNELS];
        for frame in 800..1_600 {
            samples[frame * CHANNELS] = 1.0;
            samples[frame * CHANNELS + 1] = 1.0;
        }
        let table = AudioFrameTable::compute(&buffer(samples)).expect("analysis");
        assert!(table.frames.iter().any(|frame| frame.beat_onset > 0.0));
        assert!(table
            .frames
            .iter()
            .all(|frame| frame.bands.iter().all(|v| (0.0..=1.0).contains(v))));
    }

    #[test]
    fn waveform_levels_have_peaks() {
        let samples = (0..2_000)
            .flat_map(|i| {
                let v = if i % 2 == 0 { -0.75 } else { 0.75 };
                [v, v]
            })
            .collect();
        let peaks = WaveformPeaks::compute(&buffer(samples)).expect("waveform");
        assert_eq!(peaks.levels.len(), 4);
        assert!(peaks
            .level(0)
            .expect("level")
            .peaks
            .iter()
            .any(|p| p.max > 0.7));
    }
}
