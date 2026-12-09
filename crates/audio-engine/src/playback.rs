//! Lock-free real-time output for canonical stereo `f32` samples.
//!
//! The cpal callback owns only the consumer half of a preallocated SPSC ring.
//! It never allocates, takes a lock, formats data, or performs I/O.  A small
//! control worker fills that ring outside the audio thread and handles seek
//! requests.
use crate::clock::MasterClock;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::{
    traits::{Consumer, Producer, Split},
    HeapRb,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const CONTROL_NONE: u64 = u64::MAX;
const RING_SECONDS: usize = 1;

fn output_error(message: impl Into<String>) -> project_schema::AppError {
    project_schema::AppError::new("audio_output", message)
}

/// A CPAL output stream fed by an allocation-free callback.
pub struct PlaybackEngine {
    stream: cpal::Stream,
    running: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    seek_request: Arc<AtomicU64>,
    flush: Arc<AtomicBool>,
    cursor_frames: Arc<AtomicU64>,
    source_len_frames: u64,
    clock: Arc<MasterClock>,
    stream_error: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl PlaybackEngine {
    /// Opens the default output device (WASAPI on Windows) and starts a silent
    /// stream. The stream becomes audible after [`Self::play`] is called.
    ///
    /// `samples` must be interleaved stereo samples at 48 kHz. The caller owns
    /// the buffer for the lifetime of this engine through the returned `Arc`.
    pub fn try_new(
        samples: Arc<Vec<f32>>,
        clock: Arc<MasterClock>,
    ) -> Result<Self, project_schema::AppError> {
        if samples.len() % 2 != 0 {
            return Err(output_error(
                "interleaved audio buffer must contain complete stereo frames",
            ));
        }
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| output_error("no default audio output device is available"))?;
        let supported = device
            .default_output_config()
            .map_err(|e| output_error(format!("could not query default output config: {e}")))?;
        let config: cpal::StreamConfig = supported.clone().into();
        let channels = config.channels as usize;
        if channels == 0 {
            return Err(output_error("audio device reports zero output channels"));
        }
        let capacity = (config.sample_rate.0 as usize)
            .saturating_mul(channels)
            .saturating_mul(RING_SECONDS)
            .max(channels * 256);
        let ring = HeapRb::<f32>::new(capacity);
        let (mut producer, mut consumer) = ring.split();

        let running = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let seek_request = Arc::new(AtomicU64::new(CONTROL_NONE));
        let flush = Arc::new(AtomicBool::new(false));
        let cursor_frames = Arc::new(AtomicU64::new(0));
        let stream_error = Arc::new(AtomicBool::new(false));
        let source_len_frames = (samples.len() / 2) as u64;

        let cb_running = Arc::clone(&running);
        let cb_flush = Arc::clone(&flush);
        let cb_error = Arc::clone(&stream_error);
        let err_fn = move |_error: cpal::StreamError| {
            // The callback's error handler only records a bit. Logging here
            // would violate the real-time thread contract.
            cb_error.store(true, Ordering::Release);
        };
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                let run = Arc::clone(&cb_running);
                let flush = Arc::clone(&cb_flush);
                device.build_output_stream(
                    &config,
                    move |data: &mut [f32], _| {
                        render_f32(data, channels, &mut consumer, &run, &flush);
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let run = Arc::clone(&cb_running);
                let flush = Arc::clone(&cb_flush);
                device.build_output_stream(
                    &config,
                    move |data: &mut [i16], _| {
                        render_i16(data, channels, &mut consumer, &run, &flush);
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let run = Arc::clone(&cb_running);
                let flush = Arc::clone(&cb_flush);
                device.build_output_stream(
                    &config,
                    move |data: &mut [u16], _| {
                        render_u16(data, channels, &mut consumer, &run, &flush);
                    },
                    err_fn,
                    None,
                )
            }
            format => {
                return Err(output_error(format!(
                    "unsupported output sample format: {format:?}"
                )))
            }
        }
        .map_err(|e| output_error(format!("could not build output stream: {e}")))?;
        stream
            .play()
            .map_err(|e| output_error(format!("could not start output stream: {e}")))?;

        // The control worker is deliberately the only producer. Its short
        // sleeps avoid busy spinning while keeping the ring topped up.
        let worker_running = Arc::clone(&running);
        let worker_stop = Arc::clone(&stop);
        let worker_seek = Arc::clone(&seek_request);
        let worker_cursor = Arc::clone(&cursor_frames);
        let worker_clock = Arc::clone(&clock);
        let source = Arc::clone(&samples);
        let worker = thread::Builder::new()
            .name("audio-output-fill".to_owned())
            .spawn(move || {
                while !worker_stop.load(Ordering::Acquire) {
                    let requested = worker_seek.swap(CONTROL_NONE, Ordering::AcqRel);
                    if requested != CONTROL_NONE {
                        worker_cursor.store(requested.min(source_len_frames), Ordering::Release);
                    }
                    if !worker_running.load(Ordering::Acquire) {
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    let mut progressed = false;
                    while worker_running.load(Ordering::Acquire) {
                        let frame = worker_cursor.load(Ordering::Relaxed);
                        if frame >= source_len_frames {
                            worker_running.store(false, Ordering::Release);
                            worker_clock.pause();
                            break;
                        }
                        let left = source[(frame as usize) * 2];
                        let right = source[(frame as usize) * 2 + 1];
                        // If the ring is full, yield until the callback frees
                        // space; try_push never allocates or blocks.
                        if producer.try_push(left).is_err() || producer.try_push(right).is_err() {
                            thread::sleep(Duration::from_millis(1));
                            break;
                        }
                        worker_cursor.fetch_add(1, Ordering::Relaxed);
                        progressed = true;
                    }
                    if !progressed {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
            })
            .map_err(|e| output_error(format!("could not start audio worker: {e}")))?;

        Ok(Self {
            stream,
            running,
            stop,
            seek_request,
            flush,
            cursor_frames,
            source_len_frames,
            clock,
            stream_error,
            worker: Some(worker),
        })
    }

    pub fn play(&self) {
        self.clock.play();
        self.running.store(true, Ordering::Release);
    }
    pub fn pause(&self) {
        self.running.store(false, Ordering::Release);
        self.clock.pause();
    }
    pub fn seek_ms(&self, position_ms: u64) {
        let frame = position_ms.saturating_mul(48_000) / 1_000;
        self.cursor_frames
            .store(frame.min(self.source_len_frames), Ordering::Release);
        self.seek_request
            .store(frame.min(self.source_len_frames), Ordering::Release);
        self.flush.store(true, Ordering::Release);
        self.clock.seek_ms(position_ms);
    }
    pub fn current_time_ms(&self) -> u64 {
        self.clock.current_time_ms()
    }
    pub fn is_playing(&self) -> bool {
        self.running.load(Ordering::Acquire) && self.clock.is_playing()
    }
    pub fn stream_error(&self) -> bool {
        self.stream_error.load(Ordering::Acquire)
    }
    pub fn clock(&self) -> &Arc<MasterClock> {
        &self.clock
    }
    /// Returns whether the underlying stream still exists. This method is
    /// intentionally side-effect free; cpal owns the stream's device handle.
    pub fn stream(&self) -> &cpal::Stream {
        &self.stream
    }
}

impl Drop for PlaybackEngine {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn next_stereo<C: Consumer<Item = f32>>(consumer: &mut C, running: bool) -> (f32, f32) {
    if !running {
        return (0.0, 0.0);
    }
    let left = consumer.try_pop().unwrap_or(0.0);
    let right = consumer.try_pop().unwrap_or(left);
    (left, right)
}

fn flush_consumer<C: Consumer<Item = f32>>(consumer: &mut C, flush: &AtomicBool) {
    if flush.swap(false, Ordering::AcqRel) {
        while consumer.try_pop().is_some() {}
    }
}

fn render_f32<C: Consumer<Item = f32>>(
    data: &mut [f32],
    channels: usize,
    consumer: &mut C,
    running: &AtomicBool,
    flush: &AtomicBool,
) {
    flush_consumer(consumer, flush);
    for frame in data.chunks_mut(channels) {
        let (left, right) = next_stereo(consumer, running.load(Ordering::Relaxed));
        for (index, sample) in frame.iter_mut().enumerate() {
            *sample = if channels == 1 {
                (left + right) * 0.5
            } else if index == 0 {
                left
            } else if index == 1 {
                right
            } else {
                0.0
            };
        }
    }
}

fn render_i16<C: Consumer<Item = f32>>(
    data: &mut [i16],
    channels: usize,
    consumer: &mut C,
    running: &AtomicBool,
    flush: &AtomicBool,
) {
    flush_consumer(consumer, flush);
    for frame in data.chunks_mut(channels) {
        let (left, right) = next_stereo(consumer, running.load(Ordering::Relaxed));
        for (index, sample) in frame.iter_mut().enumerate() {
            let value = if channels == 1 {
                (left + right) * 0.5
            } else if index == 0 {
                left
            } else if index == 1 {
                right
            } else {
                0.0
            };
            *sample = (value.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        }
    }
}

fn render_u16<C: Consumer<Item = f32>>(
    data: &mut [u16],
    channels: usize,
    consumer: &mut C,
    running: &AtomicBool,
    flush: &AtomicBool,
) {
    flush_consumer(consumer, flush);
    for frame in data.chunks_mut(channels) {
        let (left, right) = next_stereo(consumer, running.load(Ordering::Relaxed));
        for (index, sample) in frame.iter_mut().enumerate() {
            let value = if channels == 1 {
                (left + right) * 0.5
            } else if index == 0 {
                left
            } else if index == 1 {
                right
            } else {
                0.0
            };
            *sample = (((value.clamp(-1.0, 1.0) + 1.0) * 0.5) * u16::MAX as f32) as u16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::HeapRb;

    #[test]
    fn render_callback_silences_when_paused() {
        let ring = HeapRb::<f32>::new(8);
        let (mut p, mut c) = ring.split();
        assert!(p.try_push(0.9).is_ok());
        assert!(p.try_push(-0.9).is_ok());
        let running = AtomicBool::new(false);
        let flush = AtomicBool::new(false);
        let mut out = [1.0f32; 2];
        render_f32(&mut out, 2, &mut c, &running, &flush);
        assert_eq!(out, [0.0, 0.0]);
        assert_eq!(c.try_pop(), Some(0.9));
    }

    #[test]
    fn render_callback_converts_stereo() {
        let ring = HeapRb::<f32>::new(8);
        let (mut p, mut c) = ring.split();
        p.try_push(0.25).unwrap();
        p.try_push(-0.5).unwrap();
        let running = AtomicBool::new(true);
        let flush = AtomicBool::new(false);
        let mut out = [0i16; 2];
        render_i16(&mut out, 2, &mut c, &running, &flush);
        assert!(out[0] > 8_000 && out[0] < 9_000);
        assert!(out[1] < -16_000 && out[1] > -17_000);
    }
}
