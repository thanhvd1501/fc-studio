//! CPAL input capture for microphone and Windows loopback endpoints.
//!
//! Capture callbacks only push into a preallocated SPSC queue. Consumers pull
//! samples through `read_interleaved`, so decoding/analysis can run elsewhere.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use project_schema::AppError;
use ringbuf::{
    traits::{Consumer, Producer, Split},
    HeapCons, HeapRb,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource {
    Microphone,
    WasapiLoopback,
}

pub struct CaptureEngine {
    stream: cpal::Stream,
    consumer: HeapCons<f32>,
    failed: Arc<AtomicBool>,
    sample_rate: u32,
    source: CaptureSource,
}

impl CaptureEngine {
    /// On WASAPI an input stream on a render device captures its loopback mix.
    pub fn try_new(source: CaptureSource, capacity_frames: usize) -> Result<Self, AppError> {
        let host = cpal::default_host();
        let (device, supported) = match source {
            CaptureSource::Microphone => {
                let device = host
                    .default_input_device()
                    .ok_or_else(|| AppError::new("audio_capture", "no default microphone"))?;
                let format = device
                    .default_input_config()
                    .map_err(|e| AppError::new("audio_capture", e.to_string()))?;
                (device, format)
            }
            CaptureSource::WasapiLoopback => {
                #[cfg(windows)]
                {
                    let device = host.default_output_device().ok_or_else(|| {
                        AppError::new("audio_capture_loopback", "no default render endpoint")
                    })?;
                    let format = device
                        .default_output_config()
                        .map_err(|e| AppError::new("audio_capture_loopback", e.to_string()))?;
                    (device, format)
                }
                #[cfg(not(windows))]
                return Err(AppError::new(
                    "audio_capture_loopback",
                    "WASAPI requires Windows",
                ));
            }
        };
        let config: cpal::StreamConfig = supported.clone().into();
        let channels = config.channels.max(1) as usize;
        let ring = HeapRb::<f32>::new(
            capacity_frames
                .max(256)
                .checked_mul(2)
                .ok_or_else(|| AppError::validation("capture capacity overflow"))?,
        );
        let (mut producer, consumer) = ring.split();
        let failed = Arc::new(AtomicBool::new(false));
        let error_flag = Arc::clone(&failed);
        let err = move |_e: cpal::StreamError| {
            error_flag.store(true, Ordering::Release);
        };
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &config,
                move |data: &[f32], _| push_input(data, channels, &mut producer),
                err,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                &config,
                move |data: &[i16], _| push_input(data, channels, &mut producer),
                err,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream(
                &config,
                move |data: &[u16], _| push_input(data, channels, &mut producer),
                err,
                None,
            ),
            format => {
                return Err(AppError::new(
                    "audio_capture",
                    format!("unsupported input format: {format:?}"),
                ))
            }
        }
        .map_err(|e| AppError::new("audio_capture", e.to_string()))?;
        stream
            .play()
            .map_err(|e| AppError::new("audio_capture", e.to_string()))?;
        Ok(Self {
            stream,
            consumer,
            failed,
            sample_rate: config.sample_rate.0,
            source,
        })
    }
    pub fn read_interleaved(&mut self, output: &mut [f32]) -> usize {
        let length = output.len() / 2 * 2;
        self.consumer.pop_slice(&mut output[..length])
    }
    pub fn stream_error(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn channels(&self) -> usize {
        2
    }
    pub fn source(&self) -> CaptureSource {
        self.source
    }
    pub fn stream(&self) -> &cpal::Stream {
        &self.stream
    }
}

fn push_input<T: cpal::Sample>(
    data: &[T],
    channels: usize,
    producer: &mut impl Producer<Item = f32>,
) where
    f32: cpal::FromSample<T>,
{
    for frame in data.chunks_exact(channels) {
        if producer.vacant_len() < 2 {
            break;
        }
        let left = frame[0].to_sample::<f32>();
        let right = frame.get(1).map_or(left, |r| r.to_sample::<f32>());
        producer.push_slice(&[left, right]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mono_capture_overflow_keeps_complete_stereo_pairs() {
        let (mut tx, mut rx) = HeapRb::new(3).split();
        push_input(&[16384i16, -16384], 1, &mut tx);
        let mut out = [0.0; 3];
        assert_eq!(rx.pop_slice(&mut out), 2);
        assert_eq!(out, [0.5, 0.5, 0.0]);
    }
}
