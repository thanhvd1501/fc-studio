use project_schema::{AspectRatio, BiquadBand, Project, Resolution};
use serde_json::Value;
use std::{error::Error, fs, process::Command, sync::atomic::AtomicBool};
use video_exporter::{export, Encoders};
type TestResult = Result<(), Box<dyn Error>>;

#[cfg(windows)]
fn memory() -> u64 {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::GetCurrentProcess,
    };
    unsafe {
        let mut stats: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        assert_ne!(
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut stats as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                std::mem::size_of_val(&stats) as u32
            ),
            0
        );
        stats.PrivateUsage as u64
    }
}
fn verify(resolution: Resolution, seconds: u32, fps: u32) -> TestResult {
    let enc = Encoders::detect()?;
    let dir = tempfile::Builder::new()
        .prefix("fc-export-test-")
        .tempdir()?;
    let audio = dir.path().join("tone.wav");
    let output = dir.path().join("render.mp4");
    assert!(Command::new(enc.sidecar.ffmpeg_path())
        .args([
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            if seconds == 2 {
                // Each transition peaks 75 ms into its 150 ms beat interval.
                "aevalsrc=0.125*sin(2*PI*440*t)*exp(-1800*pow(mod(t\\,0.15)-0.075\\,2)):s=48000"
            } else {
                "sine=frequency=440:sample_rate=48000"
            },
            "-t",
            &seconds.to_string()
        ])
        .arg(&audio)
        .status()?
        .success());
    let mut project = Project::default();
    project.audio_settings.track = Some(audio.to_string_lossy().into());
    project.compositions[0].duration_ms = seconds * 1000;
    if seconds == 2 {
        project.lyric_document.lines = vec![project_schema::LyricLine { id: "vietnamese".into(), start_ms: 150, end_ms: 1800, text: "những ánh sáng lấp lánh — người dệt".into(), words: vec![] }];
        project.lyric_document.settings.preset = 1;
        project.lyric_document.settings.beat_sync = true;
        project.lyric_document.animation.loop_animation = project_schema::LyricAnimation::Wave;
        let masters: Vec<Value> =
            serde_json::from_str(include_str!("../../../assets/presets/masters.json"))?;
        project.scene_fx = Some(serde_json::from_value(masters[2]["scene"].clone())?);
        let catalog: Vec<Value> =
            serde_json::from_str(include_str!("../../../assets/presets/transitions.json"))?;
        let mut seen = std::collections::HashSet::new();
        for entry in catalog {
            let style: project_schema::TransitionStyle =
                serde_json::from_value(entry["style"].clone())?;
            if seen.insert(style.family as u32) {
                let start = 150 * project.transitions.len() as u32;
                project.transitions.push(project_schema::TransitionClip {
                    id: entry["id"].to_string(),
                    from_layer_id: String::new(),
                    to_layer_id: String::new(),
                    transition: project_schema::TransitionKind::Custom,
                    start_ms: start,
                    end_ms: start + 150,
                    duration_ms: 150,
                    intensity: 0.85,
                    style: Some(style),
                });
            }
        }
    }
    let mut config = project.export_config.clone();
    config.resolution = resolution;
    config.fps = fps;
    config.output_path = Some(output.to_string_lossy().into());
    let mut samples = Vec::<u64>::new();
    let started = std::time::Instant::now();
    export(
        project.clone(),
        config.clone(),
        &enc,
        &AtomicBool::new(false),
        |frame, total| {
            if seconds >= 180 && frame.is_multiple_of(1800) {
                eprintln!(
                    "{resolution:?}: {frame}/{total} frames in {:.1}s",
                    started.elapsed().as_secs_f64()
                );
            }
            #[cfg(windows)]
            if frame >= total / 4 && frame % ((total / 12).max(1)) == 0 {
                samples.push(memory());
            }
        },
    )?;
    if let (Some(min), Some(max)) = (samples.iter().min(), samples.iter().max()) {
        eprintln!("export process private bytes after warmup: {min}..{max}");
        assert!(
            max - min < 192 * 1024 * 1024,
            "private bytes grew by more than 192 MiB"
        );
    }
    let probe = Command::new(enc.sidecar.ffprobe_path())
        .args([
            "-v",
            "error",
            "-count_packets",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(&output)
        .output()?;
    assert!(probe.status.success());
    let info: Value = serde_json::from_slice(&probe.stdout)?;
    let streams = info["streams"].as_array().ok_or("missing streams")?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .ok_or("missing video")?;
    assert_eq!(video["nb_frames"], (seconds * fps).to_string());
    assert_eq!(video["nb_read_packets"], (seconds * fps).to_string());
    assert_eq!(
        video["height"],
        video_exporter::dimensions(&project_schema::ExportConfig {
            resolution,
            ..Default::default()
        })
        .1
    );
    for field in ["color_space", "color_transfer", "color_primaries"] {
        assert_eq!(video[field], "bt709");
    }
    assert_eq!(video["color_range"], "tv");
    let audio = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .ok_or("missing audio")?;
    assert_eq!(audio["codec_name"], "aac");
    let end = audio["duration"]
        .as_str()
        .ok_or("missing duration")?
        .parse::<f64>()?;
    assert!((end - f64::from(seconds)).abs() < 1.0 / 48000.0);
    if seconds == 2 {
        let pcm = Command::new(enc.sidecar.ffmpeg_path())
            .args(["-v", "error", "-i"])
            .arg(&output)
            .args([
                "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "f32le", "pipe:1",
            ])
            .output()?;
        assert!(pcm.status.success());
        let audio: Vec<_> = pcm
            .stdout
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).abs())
            .collect();
        for clip in &project.transitions {
            let first = clip.start_ms as usize * 48;
            let end = clip.end_ms as usize * 48;
            let peak = audio[first..end]
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .ok_or("empty beat")?
                .0;
            let peak_ms = clip.start_ms as f64 + peak as f64 / 48.;
            let visual_peak = (clip.start_ms + clip.end_ms) as f64 / 2.;
            assert!(
                (peak_ms - visual_peak).abs() < 1000. / f64::from(fps),
                "beat outside video frame"
            );
        }
        let alac = dir.path().join("square.mp4");
        config.output_path = Some(alac.to_string_lossy().into());
        config.aspect_ratio = AspectRatio::Square1x1;
        config.lossless_audio = true;
        project.quick_metadata.background_media = Some(output.to_string_lossy().into());
        project.audio_settings.eq_enabled = true;
        project.audio_settings.eq_bands.push(BiquadBand {
            frequency_hz: 440.0,
            gain_db: 6.0,
            q: 1.0,
            enabled: true,
        });
        export(
            project.clone(),
            config.clone(),
            &enc,
            &AtomicBool::new(false),
            |_, _| {},
        )?;
        let probe = Command::new(enc.sidecar.ffprobe_path())
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&alac)
            .output()?;
        assert!(probe.status.success());
        let info: Value = serde_json::from_slice(&probe.stdout)?;
        assert_eq!(info["streams"][0]["width"], 720);
        assert_eq!(info["streams"][1]["codec_name"], "alac");
        let decoded = Command::new(enc.sidecar.ffmpeg_path())
            .args(["-loglevel", "error", "-i"])
            .arg(&alac)
            .args(["-map", "0:a:0", "-ac", "1", "-f", "f32le", "pipe:1"])
            .output()?;
        assert!(decoded.status.success());
        // FFmpeg's sine fixture peaks at 1/8 scale. A 6 dB centre boost doubles it.
        let peak = decoded
            .stdout
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).abs())
            .fold(0.0, f32::max);
        assert!((0.24..0.26).contains(&peak), "unexpected EQ peak {peak}");
        let cancelled = dir.path().join("cancelled.mp4");
        config.output_path = Some(cancelled.to_string_lossy().into());
        let stop = AtomicBool::new(false);
        let result = export(project, config, &enc, &stop, |i, _| {
            if i == 4 {
                stop.store(true, std::sync::atomic::Ordering::Release)
            }
        });
        assert_eq!(result.unwrap_err().code, "cancelled");
        assert!(!cancelled.exists());
        assert_eq!(
            fs::read_dir(dir.path())?.count(),
            3,
            "temporary export leaked"
        );
    }
    Ok(())
}
#[test]
fn short_mp4() -> TestResult {
    verify(Resolution::Hd720p, 2, 30)
}

#[test]
fn karaoke_cue_boundaries_survive_mp4_encoding() -> TestResult {
    let encoders = Encoders::detect()?;
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("timed-lyrics.mp4");
    let mut project = Project::default();
    project.compositions[0].duration_ms = 1_000;
    project.mood_palette.background = "#000000".into();
    project.mood_palette.secondary = "#000000".into();
    let lyrics = &mut project.lyric_document;
    lyrics.settings.in_ms = 0;
    lyrics.settings.out_ms = 0;
    lyrics.lines.push(project_schema::LyricLine {
        id: "cue".into(),
        start_ms: 250,
        end_ms: 750,
        text: "những ánh sáng lấp lánh — người dệt".into(),
        words: Vec::new(),
    });
    let config = project_schema::ExportConfig {
        resolution: Resolution::Hd720p,
        output_path: Some(output.to_string_lossy().into_owned()),
        fps: 12,
        include_audio: false,
        ..Default::default()
    };
    export(project, config, &encoders, &AtomicBool::new(false), |_, _| {})?;
    // Decode the published stream in presentation order. The downsampled luma
    // retains the lettering while avoiding dependence on a specific H.264 encoder.
    let decoded = Command::new(encoders.sidecar.ffmpeg_path())
        .args(["-v", "error", "-i"]).arg(&output)
        .args(["-vf", "scale=320:180", "-pix_fmt", "gray", "-f", "rawvideo", "pipe:1"])
        .output()?;
    assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
    let plane = 320 * 180;
    assert_eq!(decoded.stdout.len(), plane * 12);
    for (frame, pixels) in decoded.stdout.chunks_exact(plane).enumerate() {
        let ink = pixels.iter().filter(|&&luma| luma > 80).count();
        assert_eq!(ink > 30, (3..9).contains(&frame), "frame {frame} has {ink} bright pixels");
    }
    Ok(())
}
#[test]
fn title_card_and_timed_lyrics_survive_mp4_encoding() -> TestResult {
    let encoders = Encoders::detect()?;
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("title-card.mp4");
    let mut project = Project::default();
    project.compositions[0].duration_ms = 1_000;
    project.mood_palette.background = "#000000".into();
    project.mood_palette.secondary = "#000000".into();
    project.lyric_document.settings.in_ms = 0;
    project.lyric_document.settings.out_ms = 0;
    project.lyric_document.lines.push(project_schema::LyricLine {
        id: "cue".into(),
        start_ms: 250,
        end_ms: 750,
        text: "Những ánh sáng lấp lánh".into(),
        words: Vec::new(),
    });
    let style = |x: f32, y: f32| serde_json::json!({
        "x": x, "y": y, "width": 40, "height": 12, "fontSizePx": 60,
        "fontFamily": "Segoe UI", "weight": 600, "align": "center", "color": "#FFFFFF"
    });
    project.quick_metadata.song_title = "Chạm sóng".into();
    project.quick_metadata.artist_or_channel = "Mây Xanh".into();
    project.quick_metadata.title_card = Some(serde_json::from_value(serde_json::json!({
        "enabled": true, "templateId": "test",
        "title": style(25., 20.), "artist": style(75., 20.),
        "quotes": [
            {"text": "Một sớm bình yên", "style": style(50., 40.)},
            {"text": "Nắng tràn\nqua từng kẽ lá", "style": style(50., 60.)}
        ]
    }))?);
    let config = project_schema::ExportConfig {
        resolution: Resolution::Hd720p,
        output_path: Some(output.to_string_lossy().into_owned()),
        fps: 12,
        include_audio: false,
        ..Default::default()
    };
    let saved = Project::from_json(&project.to_json()?)?;
    export(saved, config, &encoders, &AtomicBool::new(false), |_, _| {})?;
    let decoded = Command::new(encoders.sidecar.ffmpeg_path())
        .args(["-v", "error", "-i"]).arg(&output)
        .args(["-vf", "scale=320:180", "-pix_fmt", "gray", "-f", "rawvideo", "pipe:1"])
        .output()?;
    assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
    let plane = 320 * 180;
    assert_eq!(decoded.stdout.len(), plane * 12);
    for (frame, pixels) in decoded.stdout.chunks_exact(plane).enumerate() {
        let visible = |x: usize, y: usize| {
            (y - 10..y + 10)
                .flat_map(|row| &pixels[row * 320 + x - 60..row * 320 + x + 60])
                .filter(|&&v| v > 80)
                .count() > 30
        };
        for (x, y) in [(80, 36), (240, 36), (160, 72), (160, 108)] {
            assert!(visible(x, y), "missing static label ({x},{y}) in frame {frame}");
        }
        assert_eq!(visible(160, 145), (3..9).contains(&frame), "cue frame {frame}");
    }
    Ok(())
}
#[test]
#[ignore = "three-minute hardware acceptance run"]
fn full_hd_and_4k() -> TestResult {
    for resolution in [Resolution::FullHd1080p, Resolution::Uhd4K] {
        verify(resolution, 180, 60)?;
    }
    Ok(())
}
