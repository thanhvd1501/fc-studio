//! Sample-clock-preserving club processing shared by device preview and MP4.
use crate::{filters::EqChain, AudioBuffer, AudioFrameTable, CHANNELS, SAMPLE_RATE};
use project_schema::{AppError, AudioSettings, DjSettings, DjStyle, EqApplicationMode};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
};

// Sample peak, not a true-peak guarantee for downstream lossy codecs.
pub const DJ_PEAK_CEILING: f32 = 0.84;

pub struct DjMix {
    pub samples: Vec<f32>,
    pub spectrum: Arc<AudioFrameTable>,
}

struct Profile {
    bass: f32,
    mono_bass: f32,
    pump: f32,
    release_ms: f32,
    press: f32,
    drive: f32,
    air: f32,
    width: f32,
    echo: f32,
    echo_ms: usize,
}

fn profile(style: DjStyle) -> Profile {
    match style {
        DjStyle::Club => Profile {
            bass: 0.16,
            mono_bass: 0.48,
            pump: 0.31,
            release_ms: 115.0,
            press: 0.33,
            drive: 0.22,
            air: 0.06,
            width: 0.07,
            echo: 0.025,
            echo_ms: 122,
        },
        DjStyle::Nonstop => Profile {
            bass: 0.22,
            mono_bass: 0.57,
            pump: 0.64,
            release_ms: 158.0,
            press: 0.61,
            drive: 0.27,
            air: 0.02,
            width: 0.10,
            echo: 0.075,
            echo_ms: 182,
        },
        DjStyle::Festival => Profile {
            bass: 0.07,
            mono_bass: 0.42,
            pump: 0.43,
            release_ms: 105.0,
            press: 0.35,
            drive: 0.19,
            air: 0.22,
            width: 0.28,
            echo: 0.07,
            echo_ms: 139,
        },
        DjStyle::BassRoom => Profile {
            bass: 0.39,
            mono_bass: 0.76,
            pump: 0.39,
            release_ms: 132.0,
            press: 0.43,
            drive: 0.35,
            air: -0.08,
            width: 0.05,
            echo: 0.016,
            echo_ms: 103,
        },
        DjStyle::AfterHours => Profile {
            bass: 0.09,
            mono_bass: 0.31,
            pump: 0.22,
            release_ms: 180.0,
            press: 0.20,
            drive: 0.12,
            air: -0.24,
            width: 0.15,
            echo: 0.09,
            echo_ms: 223,
        },
    }
}

fn coefficient(ms: f32) -> f32 {
    1.0 - (-1.0 / (ms * 0.001 * SAMPLE_RATE as f32)).exp()
}
fn lowpass(hz: f32) -> f32 {
    1.0 - (-std::f32::consts::TAU * hz / SAMPLE_RATE as f32).exp()
}
fn follow(state: &mut f32, input: f32, attack: f32, release: f32) {
    *state += (input - *state) * if input > *state { attack } else { release };
}
fn check_cancel(cancelled: &impl Fn() -> bool) -> Result<(), AppError> {
    if cancelled() {
        Err(AppError::new("cancelled", "Audio preparation cancelled"))
    } else {
        Ok(())
    }
}

/// Return None on bypass/zero intensity. Stage EQ before the DJ effects only
/// when it is routed to the audible output; Track EQ affects the spectrum only.
pub fn prepare(
    samples: &[f32],
    settings: &AudioSettings,
    cancelled: impl Fn() -> bool,
) -> Result<Option<DjMix>, AppError> {
    let Some(dj) = settings.active_dj() else {
        return Ok(None);
    };
    let processed = AudioBuffer {
        samples: wet_pcm(samples, settings, dj, &cancelled)?,
    };
    let spectrum = if settings.eq_enabled && settings.eq_mode == EqApplicationMode::Track {
        AudioFrameTable::filtered_samples(processed.samples(), settings)?
    } else {
        None
    };
    let spectrum = match spectrum {
        Some(spectrum) => spectrum,
        None => AudioFrameTable::compute(&processed)?,
    };
    check_cancel(&cancelled)?;
    Ok(Some(DjMix {
        samples: processed.into_samples(),
        spectrum: Arc::new(spectrum),
    }))
}

fn mixing_gain(samples: &[f32], settings: &AudioSettings) -> Result<f32, AppError> {
    if samples.len() % CHANNELS != 0 || !settings.master_gain_db.is_finite() {
        return Err(AppError::validation("Invalid gain or stereo PCM"));
    }
    Ok(output_gain(settings.master_gain_db))
}

pub(crate) fn output_gain(db: f32) -> f32 {
    if db.is_finite() {
        10.0_f32.powf(db.clamp(-120.0, 30.0) / 20.0)
    } else {
        1.0
    }
}

fn wet_pcm(
    samples: &[f32],
    settings: &AudioSettings,
    dj: DjSettings,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<f32>, AppError> {
    let knobs = dj.controls.unwrap_or_default();
    if dj.intensity > 100 || !knobs.valid() {
        return Err(AppError::validation(
            "Invalid DJ intensity or effect amount",
        ));
    }
    let master = mixing_gain(samples, settings)?;
    check_cancel(cancelled)?;
    let mut p = profile(dj.style);
    let ratio = |value| f32::from(value) / 100.0;
    p.bass *= ratio(knobs.bass);
    p.drive *= ratio(knobs.drive);
    p.pump = (p.pump * ratio(knobs.pump)).min(0.95);
    p.echo *= ratio(knobs.echo);
    let amount = dj.intensity as f32 / 100.0;
    let left = EqChain::from_settings(settings, SAMPLE_RATE as f32)
        .map_err(|e| AppError::new("audio_eq", e))?;
    let mut eq = [left.clone(), left];
    let audible_eq = settings.eq_mode != EqApplicationMode::Track;
    let lp_bass = lowpass(142.0);
    let lp_air = lowpass(4200.0);
    let fast_attack = coefficient(5.0);
    let fast_release = coefficient(31.0);
    let long = coefficient(151.0);
    let pump_attack = coefficient(4.0);
    let pump_release = coefficient(p.release_ms);
    let level_release = coefficient(110.0);
    let limiter_release = coefficient(90.0);
    let mut delay = vec![[0.0; 2]; p.echo_ms * SAMPLE_RATE as usize / 1000];
    let mut delayed = 0;
    let mut bass = [0.0; 2];
    let mut mids = [0.0; 2];
    let (mut fast, mut slow, mut duck, mut level) = (0.0, 0.0, 0.0, 0.0);
    let mut limiter_gain = 1.0_f32;
    let (mut dry_power, mut wet_power) = (0.0_f64, 0.0_f64);
    let mut wet = Vec::with_capacity(samples.len());

    for (i, frame) in samples.chunks_exact(CHANNELS).enumerate() {
        if i % 8192 == 0 {
            check_cancel(&cancelled)?;
        }
        let dry = [frame[0], frame[1]];
        let mut input = dry;
        for ch in 0..2 {
            if audible_eq {
                input[ch] = eq[ch].process_sample(input[ch]);
            }
            input[ch] *= master;
            bass[ch] += (input[ch] - bass[ch]) * lp_bass;
            mids[ch] += (input[ch] - mids[ch]) * lp_air;
        }
        // A bass transient, not a free-running oscillator, triggers the pump.
        // Max-channel detection also works on tracks with out-of-phase stereo.
        let bass_power = bass[0].abs().max(bass[1].abs());
        follow(&mut fast, bass_power, fast_attack, fast_release);
        follow(&mut slow, bass_power, long, long);
        let transient = ((fast - slow * 1.26 - 0.003) * 3.7 / (fast + 0.015)).clamp(0.0, 1.0);
        follow(&mut duck, transient, pump_attack, pump_release);
        follow(
            &mut level,
            input[0].abs().max(input[1].abs()),
            fast_attack,
            level_release,
        );
        let compressor = if level > 0.32 {
            1.0 - p.press * (1.0 - 0.32 / level)
        } else {
            1.0
        };
        let bass_mid = (bass[0] + bass[1]) * 0.5;
        let top = [input[0] - bass[0], input[1] - bass[1]];
        let top_side = (top[0] - top[1]) * 0.5;
        let reflection = delay[delayed];
        let mut result = [0.0_f32; 2];
        for ch in 0..2 {
            let low = bass[ch] + (bass_mid - bass[ch]) * p.mono_bass;
            let wider = top[ch] + p.width * if ch == 0 { top_side } else { -top_side };
            let bright = (input[ch] - mids[ch]) * p.air;
            let driven = ((1.0 + p.bass) * low
                + (wider + bright) * (1.0 - duck * p.pump)
                + reflection[1 - ch] * p.echo)
                * compressor;
            // Smooth odd soft saturation; no noise generation or makeup gate.
            let rounded = driven * (1.0 + p.drive * 0.45) / (1.0 + p.drive * driven.abs());
            result[ch] = input[ch] + (rounded - input[ch]) * amount;
        }
        delay[delayed] = top;
        delayed += 1;
        if delayed == delay.len() {
            delayed = 0;
        }

        let peak = result[0].abs().max(result[1].abs());
        let required = if peak > DJ_PEAK_CEILING {
            DJ_PEAK_CEILING / peak
        } else {
            1.0
        };
        limiter_gain = required.min(limiter_gain + (1.0 - limiter_gain) * limiter_release);
        for (dry, value) in input.into_iter().zip(result) {
            let limited = (value * limiter_gain).clamp(-DJ_PEAK_CEILING, DJ_PEAK_CEILING);
            if knobs.level_match {
                dry_power += f64::from(dry).powi(2);
                wet_power += f64::from(limited).powi(2);
            }
            wet.push(limited);
        }
    }
    // Whole-clip RMS matching only turns wet playback DOWN; the limiter's
    // sample ceiling still holds. Never add makeup gain to a quiet source.
    if knobs.level_match && wet_power > dry_power && wet_power.is_finite() {
        let gain = (dry_power / wet_power).sqrt() as f32;
        for value in &mut wet {
            *value *= gain;
        }
    }
    check_cancel(cancelled)?;
    Ok(wet)
}

/// Transfer a tempo-adjusted PCM asset into a new independent remix file.
/// Apply audio-routed EQ, master gain and current DJ controls once; ignore
/// Track EQ (it belongs to the original spectrum, never to a flattened WAV).
pub fn render_pcm(
    samples: &[f32],
    settings: &AudioSettings,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<f32>, AppError> {
    if let Some(dj) = settings.active_dj() {
        return wet_pcm(samples, settings, dj, &cancelled);
    }
    let master = mixing_gain(samples, settings)?;
    let left = EqChain::from_settings(settings, SAMPLE_RATE as f32)
        .map_err(|e| AppError::new("audio_eq", e))?;
    let mut eq = [left.clone(), left];
    let audible_eq = settings.eq_mode != EqApplicationMode::Track;
    let mut output = Vec::with_capacity(samples.len());
    let mut peak = 0.0_f32;
    for (i, frame) in samples.chunks_exact(CHANNELS).enumerate() {
        if i % 8192 == 0 {
            check_cancel(&cancelled)?;
        }
        for (ch, sample) in frame.iter().copied().enumerate() {
            let value = if audible_eq {
                eq[ch].process_sample(sample)
            } else {
                sample
            };
            let value = value * master;
            if !value.is_finite() {
                return Err(AppError::validation(
                    "Remix produced a non-finite PCM sample",
                ));
            }
            peak = peak.max(value.abs());
            output.push(value);
        }
    }
    // With DJ bypassed, use uniform attenuation rather than new dynamics.
    if peak > DJ_PEAK_CEILING {
        let gain = DJ_PEAK_CEILING / peak;
        for value in &mut output {
            *value *= gain;
        }
    }
    check_cancel(&cancelled)?;
    Ok(output)
}

#[derive(Default)]
struct FxResult {
    version: u64,
    eq: Option<Arc<AudioFrameTable>>,
    dj: Option<Arc<DjMix>>,
    failed: bool,
}

/// App-facing readiness for applied FX, not the persisted bypass preference.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum PreviewStatus {
    Idle = 0,
    Preparing = 1,
    Ready = 2,
    Failed = 3,
}

/// FX data is shared only with the queue-filling thread, never locked inside
/// the sound-device callback. The callback checks the atomic revision to avoid
/// leaking queued wet samples after Bypass or a settings change.
#[derive(Default)]
pub struct SharedEffects {
    revision: AtomicU64,
    latest: Mutex<FxResult>,
}

impl SharedEffects {
    pub(crate) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
    pub(crate) fn wet(&self) -> Option<(u64, Arc<DjMix>)> {
        let result = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        (result.version == self.revision()).then_some(())?;
        result.dj.clone().map(|dj| (result.version, dj))
    }
}

pub struct PreviewEffects {
    tx: mpsc::Sender<(u64, AudioSettings)>,
    shared: Arc<SharedEffects>,
}

impl PreviewEffects {
    pub fn new(samples: Arc<Vec<f32>>) -> Result<Self, AppError> {
        let (tx, rx) = mpsc::channel::<(u64, AudioSettings)>();
        let shared = Arc::new(SharedEffects::default());
        let worker = shared.clone();
        thread::Builder::new()
            .name("editor-audio-effects".into())
            .spawn(move || {
                while let Ok(mut request) = rx.recv() {
                    for pending in rx.try_iter() {
                        request = pending;
                    }
                    let (version, settings) = request;
                    let stale = || worker.revision() != version;
                    if stale() {
                        continue;
                    }
                    let effect = prepare(&samples, &settings, stale).and_then(|dj| {
                        let eq = if dj.is_none() {
                            AudioFrameTable::filtered_samples(&samples, &settings)?.map(Arc::new)
                        } else {
                            None
                        };
                        Ok(FxResult {
                            version,
                            dj: dj.map(Arc::new),
                            eq,
                            failed: false,
                        })
                    });
                    let mut latest = worker.latest.lock().unwrap_or_else(|e| e.into_inner());
                    if !stale() {
                        *latest = effect.unwrap_or_else(|_| FxResult {
                            version,
                            failed: true,
                            ..FxResult::default()
                        });
                    }
                }
            })
            .map_err(|e| AppError::new("audio_fx", e.to_string()))?;
        Ok(Self { tx, shared })
    }
    pub fn source(&self) -> Arc<SharedEffects> {
        self.shared.clone()
    }
    pub fn request(&self, settings: &AudioSettings) -> Result<(), AppError> {
        let mut result = self.shared.latest.lock().unwrap_or_else(|e| e.into_inner());
        let version = self
            .shared
            .revision
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        *result = FxResult::default();
        self.tx
            .send((version, settings.clone()))
            .map_err(|e| AppError::new("audio_fx", e.to_string()))
    }
    pub fn table(&self, eq_enabled: bool) -> Option<Arc<AudioFrameTable>> {
        let latest = self.shared.latest.lock().unwrap_or_else(|e| e.into_inner());
        if latest.version != self.shared.revision() {
            return None;
        }
        latest
            .dj
            .as_ref()
            .map(|dj| dj.spectrum.clone())
            .or_else(|| if eq_enabled { latest.eq.clone() } else { None })
    }
    pub fn status(&self) -> PreviewStatus {
        let result = self.shared.latest.lock().unwrap_or_else(|e| e.into_inner());
        if result.version != self.shared.revision() {
            PreviewStatus::Preparing
        } else if result.failed {
            PreviewStatus::Failed
        } else if result.dj.is_some() {
            PreviewStatus::Ready
        } else {
            PreviewStatus::Idle
        }
    }
    pub fn dj(&self) -> Option<Arc<DjMix>> {
        self.shared.wet().map(|(_, dj)| dj)
    }
}

impl Drop for PreviewEffects {
    fn drop(&mut self) {
        self.shared.revision.fetch_add(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_schema::{BiquadBand, DjSettings};
    use std::time::{Duration, Instant};

    fn fixture() -> Vec<f32> {
        (0..48_000)
            .flat_map(|i| {
                let t = i as f32 / 48_000.0;
                let tone = |hz: f32| (std::f32::consts::TAU * hz * t).sin();
                let repeat = t % 0.25;
                let kick = 0.72 * tone(63.0) * (-repeat * 34.0).exp();
                [
                    kick + 0.18 * tone(520.0) + 0.08 * tone(6500.0),
                    0.86 * kick + 0.18 * tone(520.0) - 0.065 * tone(3900.0),
                ]
            })
            .collect()
    }
    fn settings(style: DjStyle) -> AudioSettings {
        AudioSettings {
            dj: Some(DjSettings {
                enabled: true,
                style,
                intensity: 100,
                controls: None,
            }),
            ..AudioSettings::default()
        }
    }
    fn difference(left: &[f32], right: &[f32]) -> f32 {
        left.iter()
            .zip(right)
            .map(|(l, r)| (l - r).abs())
            .sum::<f32>()
            / left.len() as f32
    }

    #[test]
    fn five_styles_sound_distinct_and_are_deterministic_at_fixed_duration() {
        let input = fixture();
        let dry_table =
            AudioFrameTable::compute(&AudioBuffer::new(input.clone()).unwrap()).unwrap();
        let mut mixes: Vec<Vec<f32>> = Vec::new();
        for style in [
            DjStyle::Club,
            DjStyle::Nonstop,
            DjStyle::Festival,
            DjStyle::BassRoom,
            DjStyle::AfterHours,
        ] {
            let first = prepare(&input, &settings(style), || false)
                .unwrap()
                .unwrap();
            let second = prepare(&input, &settings(style), || false)
                .unwrap()
                .unwrap();
            assert_eq!(first.samples.len(), input.len());
            assert_eq!(first.spectrum.frames.len(), dry_table.frames.len());
            assert_eq!(first.samples, second.samples);
            assert_eq!(first.spectrum, second.spectrum);
            assert_ne!(*first.spectrum, dry_table);
            assert!(first
                .samples
                .iter()
                .all(|x| x.is_finite() && x.abs() <= DJ_PEAK_CEILING));
            assert!(difference(&input, &first.samples) > 0.004);
            assert!(mixes
                .iter()
                .all(|prev| difference(prev, &first.samples) > 0.002));
            mixes.push(first.samples);
        }
    }

    #[test]
    fn bypass_cancel_flat_and_silence_leave_no_residual_or_clipping() {
        let input = vec![0.0; 92_000];
        let mut config = settings(DjStyle::Nonstop);
        let silent = prepare(&input, &config, || false).unwrap().unwrap();
        assert!(silent.samples.iter().all(|x| *x == 0.0));
        assert!(silent.spectrum.frames.iter().all(|frame| frame.rms == 0.0));
        let hot = prepare(&vec![0.99; 2_000], &config, || false)
            .unwrap()
            .unwrap();
        assert!(hot.samples.iter().all(|x| x.abs() <= DJ_PEAK_CEILING));
        assert!(hot.samples.iter().any(|x| x.abs() > 0.8));
        assert_eq!(
            prepare(&input, &config, || true).err().unwrap().code,
            "cancelled"
        );
        config.dj.as_mut().unwrap().enabled = false;
        assert!(prepare(&input, &config, || false).unwrap().is_none());
        config.dj.as_mut().unwrap().enabled = true;
        config.dj.as_mut().unwrap().intensity = 0;
        assert!(prepare(&input, &config, || false).unwrap().is_none());
    }

    #[test]
    fn nonstop_ducks_the_top_at_irregular_bass_onsets_not_at_a_fixed_tempo() {
        let phase = |i: usize, hz: f32| (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin();
        let input: Vec<f32> = (0_usize..41_000)
            .flat_map(|i| {
                let low: f32 = [6240_usize, 28_320]
                    .into_iter()
                    .filter_map(|onset| i.checked_sub(onset))
                    .map(|delta| 0.68 * phase(delta, 62.0) * (-(delta as f32) / 1_800.0).exp())
                    .sum();
                let signal = low + 0.15 * phase(i, 3000.0);
                [signal, signal]
            })
            .collect();
        let wet = prepare(&input, &settings(DjStyle::Nonstop), || false)
            .unwrap()
            .unwrap();
        let carrier = |ms: usize| {
            let i = ms * 48;
            (i..i + 1200)
                .map(|n| wet.samples[n * 2] * phase(n, 3000.0))
                .sum::<f32>()
                .abs()
        };
        let before = carrier(80);
        let first = carrier(150);
        let between = carrier(385);
        let second = carrier(610);
        assert!(first < before * 0.77, "first onset {first} vs {before}");
        assert!(
            between > before * 0.79,
            "mid-song recovery {between} vs {before}"
        );
        assert!(
            second < between * 0.78,
            "second onset {second} vs {between}"
        );
    }

    #[test]
    fn analysis_only_eq_preserves_dj_pcm_but_changes_visual_response() {
        let input = fixture();
        let mut config = settings(DjStyle::Club);
        let original = prepare(&input, &config, || false).unwrap().unwrap();
        config.eq_enabled = true;
        config.eq_mode = EqApplicationMode::Track;
        config.eq_bands.push(BiquadBand {
            frequency_hz: 520.0,
            gain_db: -10.0,
            q: 1.0,
            enabled: true,
        });
        let analysis = prepare(&input, &config, || false).unwrap().unwrap();
        assert_eq!(analysis.samples, original.samples);
        assert_ne!(analysis.spectrum, original.spectrum);
        config.eq_mode = EqApplicationMode::Global;
        let audible = prepare(&input, &config, || false).unwrap().unwrap();
        assert!(difference(&audible.samples, &original.samples) > 0.02);
    }

    #[test]
    fn advanced_knobs_keep_legacy_defaults_and_each_changes_the_waveform() {
        use project_schema::DjControls;
        let input = fixture();
        let mut saved = settings(DjStyle::Nonstop);
        let base = render_pcm(&input, &saved, || false).unwrap();
        saved.dj.as_mut().unwrap().controls = Some(DjControls::default());
        assert_eq!(render_pcm(&input, &saved, || false).unwrap(), base);
        for knobs in [
            DjControls {
                bass: 0,
                ..DjControls::default()
            },
            DjControls {
                drive: 0,
                ..DjControls::default()
            },
            DjControls {
                pump: 0,
                ..DjControls::default()
            },
            DjControls {
                echo: 0,
                ..DjControls::default()
            },
        ] {
            saved.dj.as_mut().unwrap().controls = Some(knobs);
            let edited = render_pcm(&input, &saved, || false).unwrap();
            assert!(difference(&edited, &base) > 0.0005);
            assert!(edited.iter().all(|v| v.abs() <= DJ_PEAK_CEILING));
        }
    }

    #[test]
    fn remix_pcm_obeys_audible_eq_bypass_and_level_match_never_boosts() {
        use project_schema::DjControls;
        let input: Vec<_> = (0..48_000)
            .flat_map(|i| {
                let signal = 0.12 * (i as f32 * std::f32::consts::TAU * 59.0 / 48_000.0).sin();
                [signal, signal]
            })
            .collect();
        let mut config = AudioSettings::default();
        assert_eq!(render_pcm(&input, &config, || false).unwrap(), input);
        config.eq_enabled = true;
        config.eq_bands.push(BiquadBand {
            frequency_hz: 59.0,
            gain_db: -4.0,
            q: 1.0,
            enabled: true,
        });
        config.eq_mode = EqApplicationMode::Track;
        assert_eq!(render_pcm(&input, &config, || false).unwrap(), input);
        config.eq_mode = EqApplicationMode::Global;
        assert!(difference(&render_pcm(&input, &config, || false).unwrap(), &input) > 0.01);

        let rms = |data: &[f32]| {
            (data.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / data.len() as f64).sqrt()
        };
        let mut config = settings(DjStyle::BassRoom);
        let before = render_pcm(&input, &config, || false).unwrap();
        assert!(rms(&before) > rms(&input) + 0.01);
        config.dj.as_mut().unwrap().controls = Some(DjControls {
            level_match: true,
            ..DjControls::default()
        });
        let matched = render_pcm(&input, &config, || false).unwrap();
        assert!((rms(&matched) - rms(&input)).abs() < 1e-6);
        assert!(matched.iter().zip(before).all(|(a, b)| a.abs() <= b.abs()));
        let zero = vec![0.0; 1024];
        assert_eq!(render_pcm(&zero, &config, || false).unwrap(), zero);
    }

    #[test]
    fn preview_uses_latest_wet_curve_and_invalidates_on_bypass() {
        let source = fixture();
        let expected = prepare(&source, &settings(DjStyle::Nonstop), || false)
            .unwrap()
            .unwrap();
        let worker = PreviewEffects::new(Arc::new(source)).unwrap();
        worker.request(&settings(DjStyle::Club)).unwrap();
        worker.request(&settings(DjStyle::Nonstop)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            if let Some(wet) = worker.dj() {
                assert_eq!(worker.status(), PreviewStatus::Ready);
                assert_eq!(wet.samples, expected.samples);
                assert_eq!(worker.table(false).unwrap(), expected.spectrum);
                break;
            }
            assert!(Instant::now() < deadline, "DJ preview processing timed out");
            thread::sleep(Duration::from_millis(4));
        }
        let mut bypass = settings(DjStyle::Nonstop);
        bypass.dj.as_mut().unwrap().enabled = false;
        let previous_revision = worker.source().revision();
        worker.request(&bypass).unwrap();
        assert_ne!(worker.source().revision(), previous_revision);
        assert!(worker.dj().is_none());
        assert!(worker.table(false).is_none());
    }
}
