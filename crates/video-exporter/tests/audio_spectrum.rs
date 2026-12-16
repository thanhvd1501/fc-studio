use audio_engine::{load_file, AudioFrameTable};
use project_schema::{Project, Resolution, SceneFx};
use std::{error::Error, process::Command, sync::atomic::AtomicBool};
use video_exporter::{export, plan_frame, Encoders};

#[test]
fn skyline_mp4_follows_the_wav_through_bass_treble_rest_and_seek() -> Result<(), Box<dyn Error>> {
    let encoders = Encoders::detect()?;
    let temp = tempfile::tempdir()?;
    let wav = temp.path().join("irregular.wav");
    let mp4 = temp.path().join("spectrum.mp4");
    let synthesized = Command::new(encoders.sidecar.ffmpeg_path())
        .args(["-v", "error", "-f", "lavfi", "-i",
            r"aevalsrc=0.4*sin(2*PI*100*t)*(between(t\,0.17\,0.4)+between(t\,1.27\,1.35))+0.3*sin(2*PI*4500*t)*between(t\,0.93\,1.15):s=48000:d=2",
            "-ac", "2"])
        .arg(&wav)
        .output()?;
    assert!(
        synthesized.status.success(),
        "{}",
        String::from_utf8_lossy(&synthesized.stderr)
    );

    let mut project = Project::default();
    project.compositions[0].duration_ms = 2_000;
    project.compositions[0].frame_rate = 30.0;
    project.audio_settings.track = Some(wav.to_string_lossy().into_owned());
    let presets: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../assets/presets/masters.json"))?;
    let preset = presets
        .iter()
        .find(|item| item["name"] == "Skyline FM")
        .unwrap();
    let mut fx: SceneFx = serde_json::from_value(preset["scene"].clone())?;
    fx.particles = None;
    fx.pan = 0.0;
    fx.zoom = 0.0;
    fx.kick = 0.0;
    project.scene_fx = Some(fx);

    // Native preview and export seek through the same immutable analysis.
    let table = AudioFrameTable::compute(&load_file(&wav)?.audio)?;
    let bass = plan_frame(&project, 9, Some(&table))?;
    let high = plan_frame(&project, 32, Some(&table))?;
    assert!(bass.globals.beat.bass > 0.5 && high.globals.beat.high > 0.5);
    assert_eq!(bass, plan_frame(&project, 9, Some(&table))?);
    project.audio_settings.enabled = false;
    let muted = plan_frame(&project, 9, Some(&table))?;
    assert_eq!(muted.scene_pulse, 0.0);
    assert!(muted.globals.spectrum.iter().all(|v| *v == 0.0));
    project.audio_settings.enabled = true;

    let mut config = project.export_config.clone();
    config.resolution = Resolution::Hd720p;
    config.fps = 30;
    config.include_audio = true;
    config.output_path = Some(mp4.to_string_lossy().into_owned());
    export(
        project,
        config,
        &encoders,
        &AtomicBool::new(false),
        |_, _| {},
    )?;
    let decoded = Command::new(encoders.sidecar.ffmpeg_path())
        .args(["-v", "error", "-i"])
        .arg(&mp4)
        .args([
            "-vf",
            "scale=320:180",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "pipe:1",
        ])
        .output()?;
    assert!(
        decoded.status.success(),
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    let frames: Vec<_> = decoded.stdout.chunks_exact(320 * 180).collect();
    assert_eq!(frames.len(), 60);
    // Skyline FM is mirrored: bass is in the middle and treble at the sides.
    // Compare above the baseline so a mere change in its glow cannot pass.
    let energy = |i: usize| {
        let mut bins = [0_u32; 2];
        for y in 80..125 {
            for x in 10_usize..310 {
                let px = y * 320 + x;
                // Ignore a few luma levels of codec noise in the background.
                let change = frames[i][px].saturating_sub(frames[0][px]);
                bins[usize::from(x.abs_diff(160) > 70)] += u32::from(change.saturating_sub(5));
            }
        }
        bins
    };
    let [low, leak_high] = energy(9);
    let [leak_low, treble] = energy(32);
    let [second_low, _] = energy(40);
    let [rest_low, rest_high] = energy(59);
    eprintln!("Skyline FM encoded luma: {:?}", [9, 32, 40, 59].map(energy));
    assert!(low > 2 * leak_high && treble > 2 * leak_low && treble > 250);
    assert!(low > 4 * rest_low && treble > 4 * rest_high && second_low > 4 * rest_low);
    Ok(())
}
