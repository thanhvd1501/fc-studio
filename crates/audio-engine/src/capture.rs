//! CPAL input capture for microphone and Windows loopback endpoints.
//!
//! Capture callbacks only push into a preallocated SPSC queue. Consumers pull
//! samples through `read_interleaved`, so decoding/analysis can run elsewhere.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::{traits::{Consumer, Producer, Split}, HeapRb, HeapCons};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use project_schema::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource { Microphone, WasapiLoopback }

pub struct CaptureEngine {
    stream: cpal::Stream,
    consumer: HeapCons<f32>,
    failed: Arc<AtomicBool>,
    channels: usize,
    sample_rate: u32,
    source: CaptureSource,
}

impl CaptureEngine {
    /// Opens the default input endpoint. For loopback, Windows users should
    /// select a loopback endpoint in the OS; CPAL does not expose a portable
    /// endpoint selector, so this returns an explicit error when the requested
    /// endpoint cannot be identified rather than silently recording a mic.
    pub fn try_new(source: CaptureSource, capacity_frames: usize) -> Result<Self, AppError> {
        let host = cpal::default_host();
        if source == CaptureSource::WasapiLoopback {
            return Err(AppError::new("audio_capture_loopback", "WASAPI loopback requires selecting a loopback input endpoint; default CPAL input is not substituted"));
        }
        let device = host.default_input_device().ok_or_else(|| AppError::new("audio_capture", "no default input device is available"))?;
        let supported = device.default_input_config().map_err(|e| AppError::new("audio_capture", e.to_string()))?;
        let config: cpal::StreamConfig = supported.clone().into();
        let channels = config.channels.max(1) as usize;
        let ring = HeapRb::<f32>::new(capacity_frames.max(256) * 2);
        let (mut producer, consumer) = ring.split();
        let failed = Arc::new(AtomicBool::new(false));
        let error_flag = Arc::clone(&failed);
        let err = move |_e: cpal::StreamError| { error_flag.store(true, Ordering::Release); };
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(&config, move |data: &[f32], _| push_input(data, channels, &mut producer), err, None),
            cpal::SampleFormat::I16 => device.build_input_stream(&config, move |data: &[i16], _| push_input_i16(data, channels, &mut producer), err, None),
            cpal::SampleFormat::U16 => device.build_input_stream(&config, move |data: &[u16], _| push_input_u16(data, channels, &mut producer), err, None),
            format => return Err(AppError::new("audio_capture", format!("unsupported input format: {format:?}"))),
        }.map_err(|e| AppError::new("audio_capture", e.to_string()))?;
        stream.play().map_err(|e| AppError::new("audio_capture", e.to_string()))?;
        Ok(Self { stream, consumer, failed, channels, sample_rate: config.sample_rate.0, source })
    }
    pub fn read_interleaved(&mut self, output: &mut [f32]) -> usize {
        let mut count = 0;
        while count < output.len() { let Some(v) = self.consumer.try_pop() else { break }; output[count] = v; count += 1; }
        count
    }
    pub fn stream_error(&self) -> bool { self.failed.load(Ordering::Acquire) }
    pub fn sample_rate(&self) -> u32 { self.sample_rate }
    pub fn channels(&self) -> usize { self.channels }
    pub fn source(&self) -> CaptureSource { self.source }
    pub fn stream(&self) -> &cpal::Stream { &self.stream }
}

fn push_input(data: &[f32], channels: usize, producer: &mut impl Producer<Item = f32>) {
    for frame in data.chunks(channels) { let l = frame.first().copied().unwrap_or(0.0); let r = frame.get(1).copied().unwrap_or(l); let _ = producer.try_push(l); let _ = producer.try_push(r); }
}
fn push_input_i16(data: &[i16], channels: usize, producer: &mut impl Producer<Item = f32>) { for frame in data.chunks(channels) { let l = frame.first().copied().unwrap_or(0) as f32 / i16::MAX as f32; let r = frame.get(1).copied().unwrap_or(frame.first().copied().unwrap_or(0)) as f32 / i16::MAX as f32; let _ = producer.try_push(l); let _ = producer.try_push(r); } }
fn push_input_u16(data: &[u16], channels: usize, producer: &mut impl Producer<Item = f32>) { for frame in data.chunks(channels) { let l = frame.first().copied().unwrap_or(32768) as f32 / 32768.0 - 1.0; let r = frame.get(1).copied().unwrap_or(frame.first().copied().unwrap_or(32768)) as f32 / 32768.0 - 1.0; let _ = producer.try_push(l); let _ = producer.try_push(r); } }
