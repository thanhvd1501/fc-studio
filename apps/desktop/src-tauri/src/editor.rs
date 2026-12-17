#[cfg(any(windows, test))]
use crate::preview_schedule::FrameKey;
use audio_engine::dj::{PreviewEffects, PreviewStatus};
use project_schema::{AppError, Project};
use std::{sync::{Arc, Mutex}, time::Instant};
use tauri::{
    ipc::{Channel, InvokeResponseBody, IpcResponse},
    State,
};

type EqTable = audio_engine::AudioFrameTable;

pub struct EditorState(pub Mutex<Session>);
pub struct Session {
    pub project: Project,
    pub audio: Option<std::sync::Arc<audio_engine::MasterClock>>,
    pub audio_settings: Option<std::sync::mpsc::Sender<project_schema::AudioSettings>>,
    pub peaks: Vec<(f32, f32)>,
    pub analysis: Option<audio_engine::AudioFrameTable>,
    effects: Option<PreviewEffects>,
    pub samples: std::sync::Arc<Vec<f32>>,
    pub loaded_source: Option<String>,
    pub position: u32,
    pub playing: bool,
    pub tick: Instant,
    sent: Instant,
    last_reported: Option<(u32, bool, bool, u8)>,
    preview_revision: u64,
    pub channel: Option<Channel<EditorPacket>>,
}
impl Default for EditorState {
    fn default() -> Self {
        Self(Mutex::new(Session {
            project: Project::default(),
            audio: None,
            audio_settings: None,
            peaks: Vec::new(),
            analysis: None,
            effects: None,
            samples: Default::default(),
            loaded_source: None,
            position: 0,
            playing: false,
            tick: Instant::now(),
            sent: Instant::now(),
            last_reported: None,
            preview_revision: 0,
            channel: None,
        }))
    }
}
#[derive(specta::Type)]
#[specta(type = specta_typescript::Unknown)]
pub struct EditorPacket(Vec<u8>);
impl IpcResponse for EditorPacket {
    fn body(self) -> tauri::Result<InvokeResponseBody> {
        Ok(self.0.into())
    }
}
impl Session {
    fn transport(&mut self, position: u32, playing: bool) {
        let duration = self
            .project
            .compositions
            .iter()
            .find(|c| c.id == self.project.main_composition_id)
            .map_or(0, |c| c.duration_ms);
        if let Some(audio) = &self.audio {
            audio.seek_ms(position.min(duration) as u64);
            if playing {
                audio.play();
            } else {
                audio.pause();
            }
        }
        self.position = position.min(duration);
        self.playing = playing;
        self.tick = Instant::now();
    }

    #[cfg(any(windows, test))]
    pub fn preview_sample(&self) -> (FrameKey, Option<Arc<EqTable>>) {
        let project = &self.project;
        let fps = project
            .compositions
            .iter()
            .find(|c| c.id == project.main_composition_id)
            .map_or(60.0, |c| c.frame_rate) as f64;
        // Use the PCM cursor, not the rounded UI milliseconds: at 60 fps,
        // sample 800 is frame 1, but truncating to 16 ms would draw frame 0.
        let frame = self.audio.as_ref().map_or_else(
            || self.position as f64 * fps / 1000.0,
            |clock| clock.current_frame() as f64 * fps / audio_engine::SAMPLE_RATE as f64,
        ) as u32;
        let filtered = self.effects.as_ref().and_then(|fx| fx.table(project.audio_settings.eq_enabled));
        (FrameKey { revision: self.preview_revision, index: frame, filtered: filtered.is_some() }, filtered)
    }

    #[cfg(any(windows, test))]
    pub fn preview_plan_at(&self, key: FrameKey, filtered: Option<&EqTable>) -> Result<render_engine::graph::FramePlan, AppError> {
        render_engine::graph::plan_frame(&self.project, key.index, filtered.or(self.analysis.as_ref()))
    }

    #[cfg(test)]
    fn preview_plan(&self) -> Result<render_engine::graph::FramePlan, AppError> {
        let (key, filtered) = self.preview_sample();
        self.preview_plan_at(key, filtered.as_deref())
    }

    pub fn frame(&mut self, fps: f32) {
        let now = Instant::now();
        let duration = self
            .project
            .compositions
            .iter()
            .find(|c| c.id == self.project.main_composition_id)
            .map_or(0, |c| c.duration_ms);
        if let Some(audio) = &self.audio {
            self.position = audio.current_time_ms() as u32;
            self.playing = audio.is_playing();
        } else if self.playing {
            let elapsed_ms = now.duration_since(self.tick).as_millis().min(u32::MAX.into()) as u32;
            self.position = self.position.saturating_add(elapsed_ms).min(duration);
            // Preserve fractional milliseconds across preview polling iterations.
            self.tick += std::time::Duration::from_millis(elapsed_ms.into());
        }
        if self.position >= duration {
            self.playing = false;
        }
        let audio = &self.project.audio_settings;
        let dj_status = if audio.enabled && audio.track.is_some() && audio.active_dj().is_some() {
            self.effects.as_ref().map_or(PreviewStatus::Idle, PreviewEffects::status)
        } else {
            PreviewStatus::Idle
        } as u8;
        let report = (self.position, self.playing, fps > 0.0, dj_status);
        if (!self.playing && self.last_reported == Some(report))
            || (self.last_reported.is_some() && now.duration_since(self.sent).as_secs_f64() < 1.0 / 60.0)
        {
            return;
        }
        if let Some(channel) = &self.channel {
            self.sent = now;
            self.last_reported = Some(report);
            let mut packet = Vec::with_capacity(18);
            packet.extend(self.position.to_le_bytes());
            let start = self.position as usize * 48 * 2;
            let mix = self.effects.as_ref().and_then(PreviewEffects::dj);
            let meter = mix.as_ref().map_or(self.samples.as_slice(), |mix| mix.samples.as_slice());
            let end = (start + 1600).min(meter.len());
            let mut vu = [0f32; 2];
            if self.playing && self.project.audio_settings.enabled && start < end {
                for pair in meter[start..end].chunks_exact(2) {
                    vu[0] = vu[0].max(pair[0].abs());
                    vu[1] = vu[1].max(pair[1].abs());
                }
            }
            packet.extend(vu[0].to_le_bytes());
            packet.extend(vu[1].to_le_bytes());
            packet.extend(fps.to_le_bytes());
            // The PCM clock can stop before the composition when a track ends.
            packet.push(u8::from(self.playing));
            packet.push(dj_status);
            if channel.send(EditorPacket(packet)).is_err() {
                self.channel = None;
            }
        }
    }
}
#[tauri::command]
#[specta::specta]
pub fn editor_connect(
    events: Channel<EditorPacket>,
    state: State<'_, EditorState>,
) -> Result<Project, AppError> {
    let mut s = state
        .0
        .lock()
        .map_err(|_| AppError::new("editor", "Editor unavailable"))?;
    s.channel = Some(events);
    s.last_reported = None;
    Ok(s.project.clone())
}
#[tauri::command]
#[specta::specta]
pub fn editor_update(project: Project, state: State<'_, EditorState>) -> Result<(), AppError> {
    project.validate()?;
    let mut s = state
        .0
        .lock()
        .map_err(|_| AppError::new("editor", "Editor unavailable"))?;
    let audio = &project.audio_settings;
    let previous = &s.project.audio_settings;
    let eq_changed = audio.eq_bands != previous.eq_bands;
    if eq_changed || audio.active_dj().is_some() {
        audio_engine::filters::EqChain::from_settings(audio, audio_engine::SAMPLE_RATE as f32)
            .map_err(|e| AppError::new("audio_eq", e))?;
    }
    let dj_change = audio.active_dj() != previous.active_dj()
        || (audio.active_dj().is_some()
            && (audio.eq_enabled != previous.eq_enabled || audio.eq_mode != previous.eq_mode
                || audio.master_gain_db != previous.master_gain_db));
    if eq_changed || dj_change {
        if let Some(worker) = s.effects.as_ref().filter(|_| audio.track.is_some()) {
            worker.request(audio)?;
        }
    }
    if let Some(tx) = s
        .audio_settings
        .as_ref()
        .filter(|_| project.audio_settings != s.project.audio_settings)
    {
        tx.send(project.audio_settings.clone())
            .map_err(|_| AppError::new("audio", "Audio worker stopped"))?;
    }
    if project.audio_settings.track.is_none() {
        s.audio = None;
        s.audio_settings = None;
        s.samples = Default::default();
        s.loaded_source = None;
        s.peaks.clear();
        s.analysis = None;
        s.effects = None;
    }
    s.project = project;
    s.preview_revision = s.preview_revision.wrapping_add(1);
    Ok(())
}
#[tauri::command]
#[specta::specta]
pub fn editor_transport(
    position: u32,
    playing: bool,
    state: State<'_, EditorState>,
) -> Result<(), AppError> {
    let mut s = state
        .0
        .lock()
        .map_err(|_| AppError::new("editor", "Editor unavailable"))?;
    s.transport(position, playing);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn editor_audio(
    source: String,
    state: State<'_, EditorState>,
) -> Result<(u32, bool, Vec<(f32, f32)>), AppError> {
    let requested_source = source.clone();
    let track = tauri::async_runtime::spawn_blocking(move || {
        if source.starts_with("https://") || source.starts_with("http://") {
            audio_engine::load_url(&source)
        } else {
            audio_engine::load_file(&source)
        }
    })
    .await
    .map_err(|e| AppError::new("audio", e.to_string()))??;
    let analysis = audio_engine::AudioFrameTable::compute(&track.audio)?;
    let peaks = audio_engine::WaveformPeaks::compute_with_levels(&track.audio, &[1024])?;
    let values: Vec<_> = peaks
        .levels
        .first()
        .map(|l| l.peaks.iter().map(|p| (p.min, p.max)).collect())
        .unwrap_or_default();
    let duration = u32::try_from(track.audio.duration_ms())
        .map_err(|_| AppError::validation("Track too long"))?;
    let clock = std::sync::Arc::new(audio_engine::MasterClock::from_duration_frames(
        track.audio.frames() as u64,
    ));
    let worker_clock = clock.clone();
    let samples = Arc::new(track.audio.into_samples());
    let stored_samples = samples.clone();
    let effects = PreviewEffects::new(stored_samples.clone())?;
    let playback_fx = effects.source();
    let (tx, rx) = std::sync::mpsc::channel::<project_schema::AudioSettings>();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        match audio_engine::PlaybackEngine::with_effects(samples, worker_clock, Some(playback_fx)) {
            Ok(audio) => {
                let _ = ready_tx.send(Ok(()));
                while let Ok(settings) = rx.recv() {
                    if audio.set_eq(&settings).is_err() {
                        break;
                    }
                }
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
        }
    });
    ready_rx
        .recv()
        .map_err(|_| AppError::new("audio", "Audio worker stopped"))??;
    let mut s = state
        .0
        .lock()
        .map_err(|_| AppError::new("editor", "Editor unavailable"))?;
    tx.send(s.project.audio_settings.clone())
        .map_err(|_| AppError::new("audio", "Audio worker stopped"))?;
    let settings = &s.project.audio_settings;
    if settings.active_dj().is_some() || !settings.eq_bands.is_empty() {
        effects.request(settings)?;
    }
    s.audio_settings = Some(tx);
    s.audio = Some(clock);
    s.effects = Some(effects);
    s.samples = stored_samples;
    s.loaded_source = Some(requested_source);
    s.position = 0;
    s.playing = false;

    s.peaks = values.clone();
    s.analysis = Some(analysis);
    s.preview_revision = s.preview_revision.wrapping_add(1);
    Ok((duration, track.lrc.is_some(), values))
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_schema::AudioSettings;
    #[test]
    fn asynchronous_eq_uses_latest_curve_and_clears_flat_settings() {
        let audio: Vec<f32> = (0..12_000)
            .flat_map(|i| {
                let v = 0.2 * (i as f32 * std::f32::consts::TAU * 440.0 / 48_000.0).sin();
                [v, -v]
            })
            .collect();
        let bands = |gain_db: f32| AudioSettings {
            eq_enabled: true,
            eq_bands: vec![project_schema::BiquadBand {
                enabled: true,
                frequency_hz: 440.0,
                gain_db,
                q: 1.0,
            }],
            ..AudioSettings::default()
        };
        let target = bands(-7.5);
        let expected = EqTable::filtered_samples(&audio, &target).unwrap().unwrap();
        let worker = PreviewEffects::new(Arc::new(audio)).unwrap();
        for n in 1..=4 {
            worker.request(&bands(n as f32)).unwrap();
        }
        worker.request(&target).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(table) = worker.table(true) {
                assert_eq!(*table, expected);
                break;
            }
            assert!(Instant::now() < deadline, "EQ worker timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        worker.request(&bands(0.0)).unwrap();
        assert!(worker.table(true).is_none());
    }

    #[test]
    fn spectrum_follows_the_sample_clock_across_pause_seek_and_replay() {
        let state = EditorState::default();
        let mut s = state.0.lock().unwrap();
        s.project.compositions[0].frame_rate = 60.0;
        let pcm = audio_engine::AudioBuffer::new(
            (0..48_000)
                .flat_map(|i| {
                    let hz = if i < 12_000 { 100.0 } else { 4_500.0 };
                    let v = 0.45 * (i as f32 * std::f32::consts::TAU * hz / 48_000.0).sin();
                    [v, -v]
                })
                .collect(),
        )
        .unwrap();
        let clock = std::sync::Arc::new(audio_engine::MasterClock::from_duration_frames(48_000));
        s.audio = Some(clock.clone());
        s.analysis = Some(audio_engine::AudioFrameTable::compute(&pcm).unwrap());
        clock.play();
        clock.seek_frame(800);
        s.frame(60.0);
        assert_eq!(s.preview_plan().unwrap().frame_index, 1);
        clock.seek_frame(8_000);
        clock.pause();
        s.frame(60.0);
        let low = s.preview_plan().unwrap();
        assert_eq!(low.frame_index, 10);
        assert!(low.globals.beat.bass > 0.5);
        s.frame(30.0);
        assert_eq!(s.preview_plan().unwrap(), low);
        clock.seek_ms(675);
        let high = s.preview_plan().unwrap();
        assert!(high.globals.beat.high > 0.5);
        assert_eq!(
            high,
            render_engine::graph::plan_frame(&s.project, 40, s.analysis.as_ref()).unwrap()
        );
        clock.seek_frame(0);
        clock.play();
        clock.seek_frame(8_000);
        assert_eq!(s.preview_plan().unwrap(), low);
        s.project.audio_settings.enabled = false;
        let muted = s.preview_plan().unwrap();
        assert_eq!(muted.globals.beat.rms, 0.0);
        assert!(muted.globals.spectrum.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn forty_layers_scrub_and_trim_remain_valid() {
        let mut p = Project::default();
        p.compositions[0].layers = (0..40)
            .map(|i| project_schema::Layer {
                id: format!("clip-{i}"),
                start_ms: i * 100,
                end_ms: 10000 + i * 100,
                ..Default::default()
            })
            .collect();
        p.validate().unwrap();
        for frame in 0..600 {
            assert!(render_engine::graph::plan_frame(&p, frame, None).is_ok());
        }
        p.compositions[0].layers[20].start_ms = 500;
        p.compositions[0].layers[20].end_ms = 700;
        p.validate().unwrap();
        assert!(render_engine::graph::plan_frame(&p, 60, None).is_ok());
    }
    #[test]
    fn replay_seeks_and_starts_once_after_audio_ends_before_composition() {
        let state = EditorState::default();
        let mut s = state.0.lock().unwrap();
        s.project.compositions[0].duration_ms = 10_000;
        let clock = std::sync::Arc::new(audio_engine::MasterClock::new(1_000));
        s.audio = Some(clock.clone());
        s.transport(0, true);
        for _ in 0..2 {
            clock.seek_frame(clock.duration_frames());
            s.frame(60.0);
            s.frame(60.0);
            assert_eq!(s.position, 1_000);
            assert!(!s.playing && !clock.is_playing());
            s.transport(0, true);
            s.frame(60.0);
            assert_eq!(s.position, 0);
            assert!(s.playing && clock.is_playing());
        }
    }

    #[test]
    fn transport_stops_at_end() {
        let state = EditorState::default();
        let mut s = state.0.lock().unwrap();
        s.project.compositions[0].duration_ms = 1;
        s.playing = true;
        s.tick = Instant::now() - std::time::Duration::from_millis(10);
        s.frame(60.0);
        assert_eq!(s.position, 1);
        assert!(!s.playing);
    }
}

#[derive(Default)]
pub struct MicState(pub Mutex<Option<std::sync::mpsc::Sender<()>>>);
#[tauri::command]
#[specta::specta]
pub fn editor_mic_stop(state: State<'_, MicState>) -> Result<(), AppError> {
    if let Some(tx) = state
        .0
        .lock()
        .map_err(|_| AppError::new("mic", "Capture unavailable"))?
        .as_ref()
    {
        let _ = tx.send(());
    }
    Ok(())
}
#[tauri::command]
#[specta::specta]
pub async fn editor_mic(
    app: tauri::AppHandle,
    state: State<'_, MicState>,
) -> Result<String, AppError> {
    use tauri::Manager;
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::new("mic", e.to_string()))?
        .join("recordings");
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let mut slot = state
            .0
            .lock()
            .map_err(|_| AppError::new("mic", "Capture unavailable"))?;
        if slot.is_some() {
            return Err(AppError::new("mic", "Already recording"));
        }
        *slot = Some(tx);
    }
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<String, AppError> {
        use std::io::{Seek, Write};
        let mut capture =
            audio_engine::CaptureEngine::try_new(audio_engine::CaptureSource::Microphone, 96000)?;
        std::fs::create_dir_all(&directory).map_err(|e| AppError::new("mic", e.to_string()))?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| AppError::new("mic", e.to_string()))?
            .as_nanos();
        let path = directory.join(format!("mic-{stamp}.wav"));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| AppError::new("mic", e.to_string()))?;
        let write_result = (|| -> std::io::Result<()> {
            file.write_all(&[0u8; 44])?;
            let mut buffer = [0f32; 4096];
            let mut bytes = 0u32;
            let start = Instant::now();
            loop {
                let count = capture.read_interleaved(&mut buffer);
                for sample in &buffer[..count] {
                    file.write_all(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
                }
                bytes += (count * 2) as u32;
                if capture.stream_error() {
                    return Err(std::io::Error::other("Microphone disconnected"));
                }
                if rx.try_recv().is_ok() || start.elapsed().as_secs() >= 600 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let rate = capture.sample_rate();
            file.rewind()?;
            file.write_all(b"RIFF")?;
            file.write_all(&(bytes + 36).to_le_bytes())?;
            file.write_all(b"WAVEfmt ")?;
            file.write_all(&16u32.to_le_bytes())?;
            file.write_all(&1u16.to_le_bytes())?;
            file.write_all(&2u16.to_le_bytes())?;
            file.write_all(&rate.to_le_bytes())?;
            file.write_all(&(rate * 4).to_le_bytes())?;
            file.write_all(&4u16.to_le_bytes())?;
            file.write_all(&16u16.to_le_bytes())?;
            file.write_all(b"data")?;
            file.write_all(&bytes.to_le_bytes())?;
            file.sync_all()
        })();
        drop(file);
        if let Err(e) = write_result {
            let _ = std::fs::remove_file(&path);
            return Err(AppError::new("mic", e.to_string()));
        }
        Ok(path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| AppError::new("mic", e.to_string()));
    if let Ok(mut slot) = state.0.lock() {
        *slot = None;
    }
    result?
}
