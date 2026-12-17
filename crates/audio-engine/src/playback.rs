use crate::{
    clock::MasterClock,
    dj::{output_gain, SharedEffects},
    filters::{EqChain, EqRoute},
    SAMPLE_RATE,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use project_schema::{AppError, AudioSettings};
use ringbuf::{
    traits::{Consumer, Observer, Producer, Split},
    HeapRb,
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Clone, Copy)]
struct OutputFrame {
    generation: u64,
    next: u64,
    dry: [f32; 2],
    stereo: [f32; 2],
    wet: Option<(u64, [f32; 2])>,
}

fn output_error(error: impl ToString) -> AppError {
    AppError::new("audio_output", error.to_string())
}

pub struct PlaybackEngine {
    stream: cpal::Stream,
    stop: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    eq_enabled: Arc<AtomicBool>,
    gain: Arc<AtomicU32>,
    pending_eq: Arc<Mutex<Option<EqChain>>>,
    rate: u32,
    clock: Arc<MasterClock>,
    stream_error: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl PlaybackEngine {
    pub fn try_new(samples: Arc<Vec<f32>>, clock: Arc<MasterClock>) -> Result<Self, AppError> {
        Self::with_effects(samples, clock, None)
    }

    pub fn with_effects(
        samples: Arc<Vec<f32>>,
        clock: Arc<MasterClock>,
        preview_fx: Option<Arc<SharedEffects>>,
    ) -> Result<Self, AppError> {
        if samples.len() % 2 != 0 {
            return Err(output_error("expected complete stereo frames"));
        }
        if clock.duration_frames() != (samples.len() / 2) as u64 {
            return Err(output_error(
                "use MasterClock::from_duration_frames with the PCM frame count",
            ));
        }
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| output_error("no default audio output device"))?;
        let supported = device.default_output_config().map_err(output_error)?;
        let config: cpal::StreamConfig = supported.clone().into();
        let rate = config.sample_rate.0;
        let channels = config.channels as usize;
        if channels == 0 || rate == 0 {
            return Err(output_error("invalid device format"));
        }
        let ring = HeapRb::<OutputFrame>::new((rate as usize / 100).max(1024));
        let (mut producer, mut consumer) = ring.split();
        let stream_error = Arc::new(AtomicBool::new(false));
        let failed = stream_error.clone();
        let err = move |_| failed.store(true, Ordering::Release);
        let transport = clock.clone();
        let enabled = Arc::new(AtomicBool::new(true));
        let callback_enabled = enabled.clone();
        let eq_enabled = Arc::new(AtomicBool::new(false));
        let callback_eq = eq_enabled.clone();
        let callback_fx = preview_fx.clone();
        let gain = Arc::new(AtomicU32::new(1.0_f32.to_bits()));
        let callback_gain = gain.clone();
        macro_rules! stream {
            ($sample:ty) => {
                device.build_output_stream(
                    &config,
                    move |out: &mut [$sample], _| {
                        render(
                            out,
                            channels,
                            &mut consumer,
                            &transport,
                            MonitorMix {
                                eq_enabled: &callback_eq,
                                enabled: callback_enabled.load(Ordering::Acquire),
                                dj_revision: callback_fx.as_deref().map(SharedEffects::revision),
                                gain: f32::from_bits(callback_gain.load(Ordering::Acquire)),
                            },
                        )
                    },
                    err,
                    None,
                )
            };
        }
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => stream!(f32),
            cpal::SampleFormat::I16 => stream!(i16),
            cpal::SampleFormat::U16 => stream!(u16),
            format => {
                return Err(output_error(format!(
                    "unsupported output format {format:?}"
                )))
            }
        }
        .map_err(output_error)?;
        stream.play().map_err(output_error)?;

        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let pending_eq = Arc::new(Mutex::new(None::<EqChain>));
        let updates = pending_eq.clone();
        let transport = clock.clone();
        let worker = thread::Builder::new()
            .name("audio-output-fill".into())
            .spawn(move || {
                let mut generation = None;
                let mut position = 0u64;
                let mut fraction = 0u64;
                let end = (samples.len() / 2) as u64;
                let mut eq = [EqChain::new(), EqChain::new()];
                while !stopped.load(Ordering::Acquire) {
                    let (requested, cursor, playing) = transport.snapshot();
                    if generation != Some(requested) {
                        generation = Some(requested);
                        position = cursor.min(end);
                        fraction = 0;
                        for chain in &mut eq {
                            chain.reset();
                        }
                    }
                    if let Some(chain) = updates.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        eq = [chain.clone(), chain];
                    }
                    let count = producer.vacant_len().min(256);
                    if !playing || position >= end || count == 0 {
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    let wet_source = preview_fx.as_deref().and_then(SharedEffects::wet);
                    for _ in 0..count {
                        let current = position as usize * 2;
                        let next = (position + 1).min(end - 1) as usize * 2;
                        let mix = fraction as f32 / rate as f32;
                        let mut dry = [0.0; 2];
                        let mut stereo = [0.0; 2];
                        for ch in 0..2 {
                            let sample = samples[current + ch]
                                + (samples[next + ch] - samples[current + ch]) * mix;
                            dry[ch] = sample;
                            stereo[ch] = if eq[ch].route == EqRoute::Output {
                                eq[ch].process_sample(sample)
                            } else {
                                sample
                            };
                        }
                        let wet = wet_source.as_ref().map(|(revision, audio)| {
                            let interpolate = |ch| {
                                let from = audio.samples[current + ch];
                                from + (audio.samples[next + ch] - from) * mix
                            };
                            (*revision, [interpolate(0), interpolate(1)])
                        });
                        fraction += SAMPLE_RATE as u64;
                        position = (position + fraction / rate as u64).min(end);
                        fraction %= rate as u64;
                        let _ = producer.try_push(OutputFrame {
                            generation: requested,
                            next: position,
                            stereo,
                            dry,
                            wet,
                        });
                        if position == end {
                            break;
                        }
                    }
                }
            })
            .map_err(output_error)?;
        Ok(Self {
            stream,
            clock,
            stop,
            stream_error,
            rate,
            pending_eq,
            enabled,
            eq_enabled,
            gain,
            worker: Some(worker),
        })
    }

    pub fn set_eq(&self, settings: &AudioSettings) -> Result<(), AppError> {
        let mut chain = EqChain::from_settings(settings, self.rate as f32)
            .map_err(|e| AppError::new("audio_eq", e))?;
        chain.set_enabled(true);
        *self.pending_eq.lock().unwrap_or_else(|e| e.into_inner()) = Some(chain);
        self.set_eq_enabled(settings.eq_enabled);
        self.gain.store(
            output_gain(settings.master_gain_db).to_bits(),
            Ordering::Release,
        );
        self.enabled.store(settings.enabled, Ordering::Release);
        Ok(())
    }
    pub fn set_eq_enabled(&self, enabled: bool) {
        self.eq_enabled.store(enabled, Ordering::Release);
    }
    pub fn play(&self) {
        self.clock.play();
    }
    pub fn pause(&self) {
        self.clock.pause();
    }
    pub fn seek_ms(&self, ms: u64) {
        self.clock.seek_ms(ms);
    }
    pub fn current_time_ms(&self) -> u64 {
        self.clock.current_time_ms()
    }
    pub fn is_playing(&self) -> bool {
        self.clock.is_playing()
    }
    pub fn stream_error(&self) -> bool {
        self.stream_error.load(Ordering::Acquire)
    }
    pub fn clock(&self) -> &Arc<MasterClock> {
        &self.clock
    }
    pub fn stream(&self) -> &cpal::Stream {
        &self.stream
    }
}

impl Drop for PlaybackEngine {
    fn drop(&mut self) {
        self.clock.pause();
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct MonitorMix<'a> {
    eq_enabled: &'a AtomicBool,
    enabled: bool,
    dj_revision: Option<u64>,
    gain: f32,
}
fn render<T: cpal::Sample + cpal::FromSample<f32>>(
    out: &mut [T],
    channels: usize,
    queue: &mut impl Consumer<Item = OutputFrame>,
    clock: &MasterClock,
    mix: MonitorMix<'_>,
) {
    for dest in out.chunks_mut(channels) {
        let mut stereo = [0.0; 2];
        while let Some(frame) = queue.first().copied() {
            let (generation, _, playing) = clock.snapshot();
            if frame.generation != generation {
                queue.try_pop();
                continue;
            }
            if playing && clock.commit_frame(generation, frame.next) {
                // Mute the output, not the transport. Consuming muted samples
                // keeps preview, automation and the next audible frame in sync.
                stereo = if !mix.enabled {
                    [0.0; 2]
                } else if let Some((_, wet)) = frame
                    .wet
                    .filter(|(revision, _)| Some(*revision) == mix.dj_revision)
                {
                    wet
                } else if mix.eq_enabled.load(Ordering::Acquire) {
                    frame.stereo.map(|value| value * mix.gain)
                } else {
                    frame.dry.map(|value| value * mix.gain)
                };
                queue.try_pop();
            }
            break;
        }
        for (channel, sample) in dest.iter_mut().enumerate() {
            let value = if channels == 1 {
                (stereo[0] + stereo[1]) * 0.5
            } else {
                stereo.get(channel).copied().unwrap_or(0.0)
            };
            *sample = T::from_sample(value.clamp(-1.0, 1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_preserves_paused_frames_and_discards_old_seek_generation() {
        let clock = MasterClock::from_duration_frames(2);
        let (mut tx, mut rx) = HeapRb::new(2).split();
        let mut out = [1i16; 2];
        tx.try_push(OutputFrame {
            generation: 0,
            next: 1,
            dry: [1.0; 2],
            stereo: [1.0; 2],
            wet: None,
        })
        .ok()
        .unwrap();
        render(
            &mut out,
            2,
            &mut rx,
            &clock,
            MonitorMix {
                eq_enabled: &AtomicBool::new(true),
                enabled: true,
                dj_revision: None,
                gain: 1.0,
            },
        );
        assert_eq!(out, [0; 2]);
        assert_eq!(rx.occupied_len(), 1);
        clock.seek_frame(1);
        clock.play();
        render(
            &mut out,
            2,
            &mut rx,
            &clock,
            MonitorMix {
                eq_enabled: &AtomicBool::new(true),
                enabled: true,
                dj_revision: None,
                gain: 1.0,
            },
        );
        assert_eq!(out, [0; 2]);
        assert_eq!(clock.current_frame(), 1);
        tx.try_push(OutputFrame {
            generation: clock.snapshot().0,
            next: 2,
            dry: [0.0; 2],
            stereo: [0.5, -0.5],
            wet: None,
        })
        .ok()
        .unwrap();
        render(
            &mut out,
            2,
            &mut rx,
            &clock,
            MonitorMix {
                eq_enabled: &AtomicBool::new(true),
                enabled: true,
                dj_revision: None,
                gain: 1.0,
            },
        );
        assert_eq!(out, [16384, -16384]);
        assert_eq!(clock.current_frame(), 2);
        assert!(!clock.is_playing());
    }

    #[test]
    fn dj_queue_rejects_wet_frames_from_previous_revision_without_moving_the_clock() {
        let clock = MasterClock::from_duration_frames(2);
        let (mut tx, mut rx) = HeapRb::new(2).split();
        for next in 1..=2 {
            assert!(tx
                .try_push(OutputFrame {
                    generation: 0,
                    next,
                    dry: [0.25; 2],
                    stereo: [0.5; 2],
                    wet: Some((7, [0.7; 2])),
                })
                .is_ok());
        }
        clock.play();
        let mut out = [0.0_f32; 2];
        render(
            &mut out,
            2,
            &mut rx,
            &clock,
            MonitorMix {
                eq_enabled: &AtomicBool::new(false),
                enabled: true,
                dj_revision: Some(7),
                gain: 0.5,
            },
        );
        assert_eq!(out, [0.7; 2]);
        assert_eq!(clock.current_frame(), 1);
        render(
            &mut out,
            2,
            &mut rx,
            &clock,
            MonitorMix {
                eq_enabled: &AtomicBool::new(true),
                enabled: true,
                dj_revision: Some(8),
                gain: 0.5,
            },
        );
        assert_eq!(out, [0.25; 2]);
        assert_eq!(clock.current_frame(), 2);
    }

    #[test]
    fn mute_advances_without_leaking_dry_or_filtered_audio() {
        let clock = MasterClock::from_duration_frames(2);
        let (mut tx, mut rx) = HeapRb::new(2).split();
        for next in 1..=2 {
            assert!(tx
                .try_push(OutputFrame {
                    generation: 0,
                    next,
                    dry: [0.8; 2],
                    stereo: [0.5; 2],
                    wet: None,
                })
                .is_ok());
        }
        let mut out = [1.0_f32; 2];
        clock.play();
        render(
            &mut out,
            2,
            &mut rx,
            &clock,
            MonitorMix {
                eq_enabled: &AtomicBool::new(true),
                enabled: false,
                dj_revision: None,
                gain: 1.0,
            },
        );
        assert_eq!(out, [0.0; 2]);
        assert_eq!(clock.current_frame(), 1);
        render(
            &mut out,
            2,
            &mut rx,
            &clock,
            MonitorMix {
                eq_enabled: &AtomicBool::new(false),
                enabled: true,
                dj_revision: None,
                gain: 1.0,
            },
        );
        assert_eq!(out, [0.8; 2]);
        assert_eq!(clock.current_frame(), 2);
    }
}
