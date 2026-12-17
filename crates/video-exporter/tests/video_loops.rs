use project_schema::{BlendMode, LoopVideo, Project, Resolution, VideoFit};
use std::{error::Error, process::Command, sync::atomic::AtomicBool};
use video_exporter::{export, Encoders};

/// Real FFmpeg -> NV12 -> scene shaders -> MP4. Different source/output rates
/// and a non-integral final cycle expose one-frame drift and hard EOF bugs.
#[test]
fn looped_background_and_overlay_repeat_independently_under_the_song() -> Result<(), Box<dyn Error>>
{
    let enc = Encoders::detect()?;
    let ffmpeg = enc.sidecar.ffmpeg_path();
    let dir = tempfile::tempdir()?;
    let audio = dir.path().join("song.wav");
    let output = dir.path().join("render.mp4");
    let make = |file: &str,
                color: &str,
                length: &str,
                threshold: u32|
     -> Result<LoopVideo, Box<dyn Error>> {
        let path = dir.path().join(file);
        let input = format!("color=c=black:s=160x90:r=20:d={length},drawbox=color={color}:t=fill:enable='lt(n,{threshold})'");
        let result = Command::new(ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &input,
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=2048:sample_rate=48000",
                "-t",
                length,
                "-c:v",
                "libx264",
                "-bf",
                "0",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&path)
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(LoopVideo {
            source: path.to_string_lossy().into_owned(),
            enabled: true,
            fit: VideoFit::Cover,
            scale: 1.,
            opacity: 1.,
            blend_mode: BlendMode::Normal,
        })
    };
    let mut project = Project::default();
    project.quick_metadata.background_media = Some("dormant-missing.jpg".to_owned());
    project.quick_metadata.loop_background = Some(make("nền.mp4", "red", "0.5", 5)?);
    project.quick_metadata.loop_overlay = Some(LoopVideo {
        fit: VideoFit::Contain,
        scale: 0.5,
        opacity: 0.8,
        blend_mode: BlendMode::Screen,
        ..make("phủ.mp4", "blue", "0.4", 4)?
    });
    assert!(Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1.2"
        ])
        .arg(&audio)
        .status()?
        .success());
    project.audio_settings.track = Some(audio.to_string_lossy().into_owned());
    project.compositions[0].duration_ms = 1200;
    let masters: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../assets/presets/masters.json"))?;
    project.scene_fx = Some(serde_json::from_value(masters[2]["scene"].clone())?);
    let mut config = project.export_config.clone();
    config.resolution = Resolution::Hd720p;
    config.fps = 30;
    config.include_audio = true;
    config.output_path = Some(output.to_string_lossy().into_owned());
    export(project, config, &enc, &AtomicBool::new(false), |_, _| {})?;

    let decode = |args: &[&str]| -> Result<Vec<u8>, Box<dyn Error>> {
        let result = Command::new(ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&output)
            .args(args)
            .arg("pipe:1")
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(result.stdout)
    };
    let frames = decode(&[
        "-map",
        "0:v:0",
        "-vf",
        "scale=160:90",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
    ])?;
    let size = 160 * 90 * 3;
    assert_eq!(frames.len(), 36 * size);
    for (i, frame) in frames.chunks_exact(size).enumerate() {
        let outside = &frame[(24 * 160 + 24) * 3..][..3];
        let inside = &frame[(30 * 160 + 49) * 3..][..3];
        assert_eq!(outside[0] > 130, i % 15 < 8, "background {i} {outside:?}");
        assert_eq!(inside[2] > 130, i % 12 < 6, "overlay {i} {inside:?}");
        assert!(
            outside[2] < 100,
            "overlay leaked past scale: {i} {outside:?}"
        );
    }
    // The MP4 must contain only the 440 Hz song, not either source's 2048 Hz tone.
    let pcm = decode(&["-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "f32le"])?;
    let samples: Vec<_> = pcm
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
        .collect();
    assert!((57_600..=58_624).contains(&samples.len()));
    let magnitude = |hz: f32| {
        samples
            .iter()
            .take(48_000)
            .enumerate()
            .fold((0., 0.), |(a, b), (i, x)| {
                let (sin, cos) = (std::f32::consts::TAU * hz * i as f32 / 48_000.).sin_cos();
                (a + x * sin, b + x * cos)
            })
    };
    let song = magnitude(440.);
    let clip = magnitude(2048.);
    assert!(song.0.hypot(song.1) > 100. && song.0.hypot(song.1) > 20. * clip.0.hypot(clip.1));
    Ok(())
}
