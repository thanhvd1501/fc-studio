//! Non-destructive tempo bounce: snapshot the editor's decoded PCM, never
//! re-fetch a URL or retime a live project. Only a user-chosen, new WAV is saved.
use crate::{editor::EditorState, file_picker};
use audio_engine::{CHANNELS, SAMPLE_RATE};
use project_schema::{AppError, AudioSettings};
use render_engine::media::FfmpegSidecar;
use std::{
    fs::File,
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    ipc::{InvokeResponseBody, IpcResponse},
    State,
};

const RATE: usize = SAMPLE_RATE as usize;
const MAX_FRAMES: usize = 15 * 60 * RATE; // cap both the processing buffer and WAV size
const PREVIEW_FRAMES: usize = 20 * RATE;
const BLOCK_ALIGN: usize = CHANNELS * 3; // stereo PCM24
const HEADER: usize = 44;

#[derive(serde::Serialize, specta::Type, Default)]
pub struct DjBpm {
    bpm: Option<f64>,
    confidence: u8,
}

#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DjRemix {
    path: String,
    source: String,
    duration_ms: u32,
    peak_dbfs: Option<f32>,
}

#[derive(specta::Type)]
#[specta(type = specta_typescript::Unknown)]
pub struct DjAudioPacket(Vec<u8>);

impl IpcResponse for DjAudioPacket {
    fn body(self) -> tauri::Result<InvokeResponseBody> {
        Ok(self.0.into())
    }
}

#[derive(Default)]
pub struct RemixState {
    destination: Mutex<Option<String>>,
    rendering: Arc<Mutex<()>>,
    latest: Arc<Mutex<Option<Audition>>>,
}

struct Audition {
    path: String,
    file: File, // read exactly the file we created; never open a path supplied by IPC
    frames: usize,
}

fn failure(error: impl std::fmt::Display) -> AppError {
    AppError::new("dj_remix", error.to_string())
}

struct Track {
    source: String,
    samples: Arc<Vec<f32>>,
    settings: AudioSettings,
}

fn snapshot(editor: &EditorState) -> Result<Track, AppError> {
    let session = editor.0.lock().map_err(|_| failure("Editor unavailable"))?;
    let settings = &session.project.audio_settings;
    let source = settings
        .track
        .as_ref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| failure("Hãy chọn một bài nhạc trước."))?;
    if session.loaded_source.as_ref() != Some(source) || session.samples.is_empty() {
        return Err(failure("Bài nhạc đang thay đổi. Đợi nạp xong rồi thử lại."));
    }
    Ok(Track {
        source: source.clone(),
        samples: session.samples.clone(),
        settings: settings.clone(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn dj_estimate_bpm(editor: State<'_, EditorState>) -> Result<DjBpm, AppError> {
    let samples = snapshot(&editor)?.samples;
    tauri::async_runtime::spawn_blocking(move || estimate_bpm(&samples))
        .await
        .map_err(failure)
}

#[tauri::command]
#[specta::specta]
pub async fn choose_dj_remix_file(
    window: tauri::WebviewWindow,
    suggested_name: String,
    state: State<'_, RemixState>,
) -> Result<Option<String>, AppError> {
    let result = file_picker::choose_remix(window, suggested_name).await?;
    let mut destination = state
        .destination
        .lock()
        .map_err(|_| failure("Remix unavailable"))?;
    *destination = None;
    if let Some(name) = &result {
        validate_destination(Path::new(name))?;
        *destination = Some(name.clone());
    }
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub async fn dj_render_remix(
    tempo_percent: f64,
    output_path: String,
    editor: State<'_, EditorState>,
    state: State<'_, RemixState>,
) -> Result<DjRemix, AppError> {
    let track = snapshot(&editor)?;
    {
        let mut chosen = state
            .destination
            .lock()
            .map_err(|_| failure("Remix unavailable"))?;
        if chosen.as_ref() != Some(&output_path) {
            return Err(failure("Hãy chọn nơi lưu bản remix mới."));
        }
        *chosen = None;
    }
    let rendering = state.rendering.clone();
    let latest = state.latest.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = rendering
            .try_lock()
            .map_err(|_| failure("Đang tạo một bản remix khác."))?;
        let (result, audition) = bounce(track, tempo_percent, output_path)?;
        *latest.lock().map_err(|_| failure("Remix unavailable"))? = Some(audition);
        Ok(result)
    })
    .await
    .map_err(failure)?
}

#[tauri::command]
#[specta::specta]
pub async fn dj_audition_remix(
    path: String,
    start_ms: u32,
    state: State<'_, RemixState>,
) -> Result<DjAudioPacket, AppError> {
    let latest = state.latest.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut last = latest.lock().map_err(|_| failure("Remix unavailable"))?;
        last.as_mut()
            .filter(|audio| audio.path == path)
            .ok_or_else(|| failure("Chỉ có thể nghe thử bản remix vừa tạo."))?
            .excerpt(start_ms)
    })
    .await
    .map_err(failure)?
}

fn validate_destination(path: &Path) -> Result<(), AppError> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        || !path
            .file_name()
            .is_some_and(|s| !s.to_string_lossy().contains(':'))
    {
        return Err(failure("Hãy chọn một tệp .wav mới."));
    }
    if path.try_exists().map_err(failure)? {
        return Err(failure(
            "Tệp đã tồn tại. Hãy chọn tên khác để giữ nguyên bản cũ.",
        ));
    }
    Ok(())
}

fn output_frames(sample_count: usize, tempo: f64) -> Result<usize, AppError> {
    if !(80.0..=125.0).contains(&tempo) {
        return Err(failure("Tốc độ phải từ 80% đến 125%."));
    }
    if sample_count % CHANNELS != 0 || sample_count / CHANNELS < RATE / 4 {
        return Err(failure("Bản nhạc phải dài ít nhất 0,25 giây."));
    }
    let frames = ((sample_count / CHANNELS) as f64 * 100.0 / tempo).round() as usize;
    if frames > MAX_FRAMES {
        return Err(failure(
            "Bản remix sau đổi tốc độ không được dài quá 15 phút.",
        ));
    }
    Ok(frames)
}

fn bounce(track: Track, tempo: f64, path: String) -> Result<(DjRemix, Audition), AppError> {
    let target = Path::new(&path);
    validate_destination(target)?;
    let frames = output_frames(track.samples.len(), tempo)?;
    // Check the destination is writable before spending time on DSP.
    let mut tmp = tempfile::NamedTempFile::new_in(target.parent().unwrap()).map_err(failure)?;
    let adjusted;
    let pcm = if tempo == 100.0 {
        track.samples.as_slice()
    } else {
        adjusted = stretch(track.samples.as_slice(), frames, tempo)?;
        adjusted.as_slice()
    };
    let mix = audio_engine::dj::render_pcm(pcm, &track.settings, || false)?;
    let peak_dbfs = write_wav(tmp.as_file_mut(), &mix)?;
    tmp.as_file().sync_all().map_err(failure)?;
    // Persist to a sibling atomically, failing even if another process just
    // created this path while the remix was rendering.
    let file = tmp
        .persist_noclobber(target)
        .map_err(|e| failure(e.error))?;
    let result = DjRemix {
        path: path.clone(),
        source: track.source,
        duration_ms: (frames * 1000 / RATE) as u32,
        peak_dbfs,
    };
    Ok((result, Audition { path, file, frames }))
}

// WSOLA via the bundled FFmpeg. Only generated numbers and anonymous PCM
// pipes reach the executable. Read and write concurrently to avoid deadlocks.

fn stretch(samples: &[f32], frames: usize, tempo: f64) -> Result<Vec<f32>, AppError> {
    let ffmpeg = FfmpegSidecar::discover()?;
    let mut cmd = Command::new(ffmpeg.ffmpeg_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    // Time stretching operates in windows; pad/trim the partial final window
    // to the exact requested number of frames, not an approximate media timestamp.
    let filter = format!(
        "atempo={:.10},apad=whole_len={frames},atrim=end_sample={frames}",
        tempo / 100.0
    );
    let mut child = cmd
        .args([
            "-nostdin",
            "-v",
            "error",
            "-hide_banner",
            "-f",
            "f32le",
            "-ar",
            &RATE.to_string(),
            "-ac",
            "2",
            "-i",
            "pipe:0",
            "-af",
            &filter,
            "-f",
            "f32le",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failure)?;
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || -> io::Result<()> {
            let mut bytes = Vec::with_capacity(32768);
            for chunk in samples.chunks(8192) {
                bytes.clear();
                for sample in chunk {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                input.write_all(&bytes)?;
            }
            Ok(())
        });
        let reader = scope.spawn(move || -> io::Result<Vec<f32>> {
            let mut pcm = Vec::with_capacity(frames * CHANNELS);
            let mut bytes = [0u8; 32768];
            while pcm.len() < frames * CHANNELS {
                let n = ((frames * CHANNELS - pcm.len()) * 4).min(bytes.len());
                output.read_exact(&mut bytes[..n])?;
                for b in bytes[..n].chunks_exact(4) {
                    pcm.push(f32::from_le_bytes(b.try_into().unwrap()));
                }
            }
            Ok(pcm)
        });
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => {
                    return Err(failure(
                        "FFmpeg không đổi được tốc độ. Hãy kiểm tra bộ lọc atempo.",
                    ))
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failure("FFmpeg không hoàn tất đổi tốc độ đúng hạn."));
                }
            }
        }
        let written = writer.join().map_err(|_| failure("PCM input"))?;
        let pcm = reader
            .join()
            .map_err(|_| failure("PCM output"))?
            .map_err(failure)?;
        // atrim may close stdin early after obtaining all requested frames.
        // Ignore only that pipe close, after a successful exit and exact read.
        if let Err(e) = written {
            if e.kind() != io::ErrorKind::BrokenPipe {
                return Err(failure(e));
            }
        }
        if !pcm.iter().all(|v| v.is_finite()) {
            return Err(failure("Dữ liệu âm thanh không hợp lệ."));
        }
        Ok(pcm)
    })
}

fn wav_header(frames: usize) -> [u8; HEADER] {
    let data = (frames * BLOCK_ALIGN) as u32;
    let mut h =
        *b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\0\0\0\0\0\0\0\0\x06\0\x18\0data\0\0\0\0";
    h[4..8].copy_from_slice(&(36 + data).to_le_bytes());
    h[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(SAMPLE_RATE * BLOCK_ALIGN as u32).to_le_bytes());
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

fn write_wav(file: &mut File, samples: &[f32]) -> Result<Option<f32>, AppError> {
    let mut out = BufWriter::with_capacity(65536, file);
    out.write_all(&wav_header(samples.len() / CHANNELS))
        .map_err(failure)?;
    let mut peak = 0i32;
    for sample in samples {
        if !sample.is_finite() || sample.abs() > 1.0 {
            return Err(failure("Tín hiệu vượt giới hạn PCM."));
        }
        let fixed = (sample * 8388608.0).round().clamp(-8388608.0, 8388607.0) as i32;
        peak = peak.max(fixed.abs());
        out.write_all(&fixed.to_le_bytes()[..3]).map_err(failure)?;
    }
    out.flush().map_err(failure)?;
    Ok((peak > 0).then(|| 20.0 * (peak as f32 / 8388608.0).log10()))
}

impl Audition {
    fn excerpt(&mut self, start_ms: u32) -> Result<DjAudioPacket, AppError> {
        let start = (u64::from(start_ms) * u64::from(SAMPLE_RATE) / 1000) as usize;
        if start >= self.frames {
            return Err(failure("Vị trí nghe thử nằm ngoài bản remix."));
        }
        let n = PREVIEW_FRAMES.min(self.frames - start);
        self.file
            .seek(SeekFrom::Start((HEADER + start * BLOCK_ALIGN) as u64))
            .map_err(failure)?;
        let mut bytes = vec![0; HEADER + n * BLOCK_ALIGN];
        bytes[..HEADER].copy_from_slice(&wav_header(n));
        self.file
            .read_exact(&mut bytes[HEADER..])
            .map_err(failure)?;
        Ok(DjAudioPacket(bytes))
    }
}

// 5 ms hops; focus on the middle minute rather than a fade-in/out. Build
// separate stereo-power envelopes for kicks and broad-band transients so
// phase-inverted channels do not cancel or invent a tempo.
fn estimate_bpm(samples: &[f32]) -> DjBpm {
    const HOPS: usize = 200;
    const HOP: usize = RATE / HOPS;
    let count = (samples.len() / CHANNELS).min(60 * RATE);
    if count < 8 * RATE {
        return DjBpm::default();
    }
    let offset = (samples.len() / CHANNELS - count) / 2 * CHANNELS;
    let mut envelope = Vec::<[f32; 2]>::with_capacity(count / HOP);
    let mut low = [0.0; 2];
    let alpha = 1.0 - (-std::f32::consts::TAU * 160.0 / RATE as f32).exp();
    for hop in samples[offset..offset + count * CHANNELS].chunks_exact(HOP * CHANNELS) {
        let mut energy = [0.0; 2];
        for pair in hop.chunks_exact(CHANNELS) {
            for c in 0..CHANNELS {
                low[c] += alpha * (pair[c] - low[c]);
                energy[0] += low[c] * low[c];
                energy[1] += pair[c] * pair[c];
            }
        }
        envelope.push(energy);
    }
    // Compare adjacent 20 ms windows; the relative gate suppresses noise
    // and the small RMS ripple of sustained notes.
    let mut onset = Vec::with_capacity(envelope.len());
    for w in envelope.windows(8) {
        let mut change = 0.0;
        for c in 0..2 {
            let before = w[..4].iter().map(|e| e[c]).sum::<f32>().sqrt();
            let after = w[4..].iter().map(|e| e[c]).sum::<f32>().sqrt();
            change += (after - before * 1.12 - 0.012).max(0.0).sqrt();
        }
        onset.push(change);
    }
    let peak = onset.iter().copied().fold(0.0, f32::max);
    if peak < 0.05 {
        return DjBpm::default();
    }
    for value in &mut onset {
        *value = (*value - peak * 0.13).max(0.0);
    }
    let mut attacks = 0;
    let mut skip = 0;
    for (i, &value) in onset.iter().enumerate() {
        if i >= skip && value > peak * 0.2 {
            attacks += 1;
            skip = i + HOPS / 8;
        }
    }
    if attacks < 8 {
        return DjBpm::default();
    }
    let mean = onset.iter().sum::<f32>() / onset.len() as f32;
    for x in &mut onset {
        *x -= mean;
    }
    // Correlate the onset train, not raw waveform pitch. Include two and
    // three beat lags so isolated matching pairs do not imply a stable grid.
    let power = onset.iter().map(|x| x * x).sum::<f32>();
    if power < 1e-6 {
        return DjBpm::default();
    }
    const MIN: usize = (HOPS * 60) / 180;
    const MAX: usize = (HOPS * 60).div_ceil(70);
    let corr: Vec<_> = (0..=MAX * 3 + 4)
        .map(|lag| {
            onset[lag..]
                .iter()
                .zip(&onset)
                .map(|(x, y)| x * y)
                .sum::<f32>()
                / power
        })
        .collect();
    let near = |lag: usize| corr[lag - 1].max(corr[lag]).max(corr[lag + 1]);
    let score = |lag: usize| 0.55 * corr[lag] + 0.30 * near(lag * 2) + 0.15 * near(lag * 3);
    let lag = (MIN..=MAX)
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))
        .unwrap();
    let best = score(lag);
    if best < 0.18 || corr[lag] < 0.12 {
        return DjBpm::default();
    }
    let (a, b, c) = (corr[lag - 1], corr[lag], corr[lag + 1]);
    let delta = ((c - a) / (2.0 * (2.0 * b - a - c)).max(1e-6)).clamp(-0.5, 0.5);
    let bpm = (60 * HOPS) as f64 / (lag as f64 + f64::from(delta));
    DjBpm {
        bpm: Some((bpm.clamp(70.0, 180.0) * 10.0).round() / 10.0),
        confidence: (best * 100.0).round().clamp(0.0, 100.0) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_schema::{DjSettings, DjStyle};
    type Test = Result<(), Box<dyn std::error::Error>>;

    fn tone(seconds: usize) -> Vec<f32> {
        (0..RATE * seconds)
            .flat_map(|i| {
                let x =
                    0.38 * (i as f64 * std::f64::consts::TAU * 440.0 / RATE as f64).sin() as f32;
                [x, -x * 0.5]
            })
            .collect()
    }

    fn pulses(bpm: Option<f64>) -> Vec<f32> {
        let mut data = vec![0.0; 16 * RATE * CHANNELS];
        let mut seed = 73u32;
        let mut position = 0;
        for i in 0..64 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let jitter = (seed as usize % 900) as isize - 450;
            let frame = position as isize + jitter;
            if i % 11 != 3 && frame > 0 && frame as usize + 4800 < 16 * RATE {
                for j in 0..4800 {
                    let amp = if i % 3 == 0 { 0.28 } else { 0.60 };
                    let x = amp
                        * (j as f32 * 60.0 * std::f32::consts::TAU / RATE as f32).sin()
                        * (-0.001 * j as f32).exp();
                    let n = (frame as usize + j) * CHANNELS;
                    data[n] = x;
                    data[n + 1] = -x;
                }
            }
            position += bpm.map_or(13000 + seed as usize % 28000, |b| {
                (60.0 * RATE as f64 / b).round() as usize
            });
        }
        data
    }

    fn track(samples: Vec<f32>) -> Track {
        let source = String::from("Original.mp3");
        Track {
            source: source.clone(),
            samples: Arc::new(samples),
            settings: AudioSettings {
                track: Some(source),
                ..Default::default()
            },
        }
    }

    #[test]
    fn bpm_has_no_guess_for_silence_tone_or_irregular_hits() {
        assert!(estimate_bpm(&vec![0.0; 10 * RATE * CHANNELS]).bpm.is_none());
        assert!(estimate_bpm(&tone(10)).bpm.is_none());
        assert!(estimate_bpm(&pulses(None)).bpm.is_none());
        for bpm in [92.0, 120.0, 128.0, 164.0] {
            let result = estimate_bpm(&pulses(Some(bpm)));
            eprintln!(
                "{bpm} BPM, jitter, missing hits: {:?} ({}%)",
                result.bpm, result.confidence
            );
            assert!((result.bpm.unwrap() - bpm).abs() < 1.2);
            assert!(result.confidence > 25);
        }
    }

    #[test]
    fn snapshot_requires_matching_pcm_and_project_and_survives_later_edits() -> Test {
        let editor = EditorState::default();
        assert!(snapshot(&editor).is_err());
        {
            let mut session = editor.0.lock().unwrap();
            session.loaded_source = Some("b.wav".into());
            session.samples = Arc::new(tone(1));
            session.project.audio_settings.track = Some("a.wav".into());
        }
        assert!(snapshot(&editor).is_err());
        editor.0.lock().unwrap().project.audio_settings.track = Some("b.wav".into());
        let captured = snapshot(&editor)?;
        editor
            .0
            .lock()
            .unwrap()
            .project
            .audio_settings
            .master_gain_db = -6.0;
        assert_eq!(captured.settings.master_gain_db, 0.0);
        assert_eq!(captured.source, "b.wav");
        Ok(())
    }

    #[test]
    fn destination_is_new_only_and_duration_is_bounded() -> Test {
        let dir = tempfile::tempdir()?;
        let existing = dir.path().join("keep.wav");
        std::fs::write(&existing, b"original")?;
        assert!(bounce(
            track(tone(1)),
            100.0,
            existing.to_string_lossy().into_owned()
        )
        .is_err());
        assert_eq!(std::fs::read(&existing)?, b"original");
        assert!(validate_destination(&dir.path().join("not.wav.exe")).is_err());
        assert!(validate_destination(Path::new("relative.wav")).is_err());
        for tempo in [f64::NAN, 79.9, 125.1] {
            assert!(output_frames(RATE * CHANNELS, tempo).is_err());
        }
        assert!(output_frames(MAX_FRAMES * CHANNELS, 80.0).is_err());
        assert_eq!(output_frames(RATE * CHANNELS, 111.5)?, 43049);
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn no_tempo_change_bakes_dsp_once_and_excerpt_matches_file() -> Test {
        let dir = tempfile::tempdir()?;
        let path = dir
            .path()
            .join("Nhạc sàn.wav")
            .to_string_lossy()
            .into_owned();
        let mut t = track(tone(1));
        t.settings.dj = Some(DjSettings {
            style: DjStyle::Nonstop,
            enabled: true,
            intensity: 87,
            controls: None,
        });
        let wet = audio_engine::dj::render_pcm(&t.samples, &t.settings, || false)?;
        assert!(t
            .samples
            .iter()
            .zip(&wet)
            .any(|(a, b)| (a - b).abs() > 0.02));
        let (result, mut latest) = bounce(t, 100.0, path.clone())?;
        assert_eq!(result.duration_ms, 1000);
        assert_eq!(result.source, "Original.mp3");
        assert!(result.peak_dbfs.unwrap() < 0.0);
        let decoded = audio_engine::load_file(&path)?.audio;
        assert_eq!(decoded.samples().len(), wet.len());
        assert!(decoded
            .samples()
            .iter()
            .zip(&wet)
            .all(|(a, b)| (a - b).abs() < 1e-6));
        let excerpt = audio_engine::decode_bytes(latest.excerpt(250)?.0, Some("wav"))?;
        assert_eq!(excerpt.samples(), &decoded.samples()[RATE / 4 * CHANNELS..]);
        assert!(latest.excerpt(1000).is_err());
        Ok(())
    }

    #[test]
    fn audition_on_silent_wav_caps_excerpt_to_twenty_seconds() -> Test {
        let dir = tempfile::tempdir()?;
        let path = dir
            .path()
            .join("silence.wav")
            .to_string_lossy()
            .into_owned();
        let (result, mut latest) = bounce(track(vec![0.0; 21 * RATE * CHANNELS]), 100.0, path)?;
        assert!(result.peak_dbfs.is_none());
        assert_eq!(
            latest.excerpt(0)?.0.len(),
            HEADER + PREVIEW_FRAMES * BLOCK_ALIGN
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg with atempo"]
    fn real_atempo_preserves_pitch_and_changes_duration_and_pulse_grid() -> Test {
        let dir = tempfile::tempdir()?;
        for tempo in [80.0, 112.5, 125.0] {
            let path = dir
                .path()
                .join(format!("{tempo}.wav"))
                .to_string_lossy()
                .into_owned();
            let (result, _) = bounce(track(tone(4)), tempo, path.clone())?;
            let audio = audio_engine::decode_file(&path)?;
            assert_eq!(audio.frames(), output_frames(RATE * CHANNELS * 4, tempo)?);
            assert_eq!(audio.duration_ms(), u64::from(result.duration_ms));
            let samples = audio.samples();
            let crossings = samples[CHANNELS * RATE / 2..CHANNELS * RATE * 5 / 2]
                .windows(3)
                .step_by(CHANNELS)
                .filter(|w| w[0] <= 0.0 && w[2] > 0.0)
                .count();
            let hz = crossings as f32 / 2.0;
            eprintln!("{tempo}%: {} ms, {} Hz", result.duration_ms, hz);
            assert!((hz - 440.0).abs() < 1.5);
        }
        let p = pulses(Some(120.0));
        let faster = stretch(&p, output_frames(p.len(), 115.0)?, 115.0)?;
        let result = estimate_bpm(&faster);
        eprintln!("120 BPM @ 115%: {:?} BPM", result.bpm);
        assert!((result.bpm.unwrap() - 138.0).abs() < 1.5);
        Ok(())
    }

    #[test]
    #[ignore = "requires DX12 and FFmpeg with H.264 and ALAC"]
    fn real_remix_wav_imported_into_mp4_preserves_audition_pcm() -> Test {
        use std::sync::atomic::AtomicBool;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("club.wav").to_string_lossy().into_owned();
        let mut t = track(tone(1));
        t.settings.dj = Some(DjSettings {
            style: DjStyle::Club,
            enabled: true,
            intensity: 87,
            controls: None,
        });
        let (info, mut audition) = bounce(t, 125.0, path.clone())?;
        assert_eq!(info.duration_ms, 800);
        let wav = audio_engine::decode_bytes(audition.excerpt(0)?.0, Some("wav"))?;
        let mut project = project_schema::Project::default();
        project.audio_settings.track = Some(path);
        project.compositions[0].duration_ms = info.duration_ms;
        project.compositions[0].frame_rate = 30.0;
        let mut cfg = project.export_config.clone();
        cfg.resolution = project_schema::Resolution::Hd720p;
        cfg.fps = 30;
        cfg.lossless_audio = true;
        cfg.include_audio = true;
        let mp4 = dir.path().join("preview.mp4");
        cfg.output_path = Some(mp4.to_string_lossy().into_owned());
        let encoders = video_exporter::Encoders::detect()?;
        video_exporter::export(project, cfg, &encoders, &AtomicBool::new(false), |_, _| {})?;
        let readback = Command::new(encoders.sidecar.ffmpeg_path())
            .args(["-v", "error", "-i"])
            .arg(mp4)
            .args(["-map", "0:a:0", "-f", "f32le", "pipe:1"])
            .output()?;
        assert!(readback.status.success());
        assert_eq!(readback.stdout.len(), wav.samples().len() * 4);
        let error = readback
            .stdout
            .chunks_exact(4)
            .zip(wav.samples())
            .map(|(b, x)| (f32::from_le_bytes(b.try_into().unwrap()) - x).abs())
            .fold(0.0, f32::max);
        eprintln!(
            "WAV audition vs ALAC MP4: {} frames, max error={error:.8}",
            wav.frames()
        );
        assert!(error < 0.00002);
        Ok(())
    }
}
