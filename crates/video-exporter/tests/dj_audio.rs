use audio_engine::{dj, load_file, AudioFrameTable};
use project_schema::{DjSettings, DjStyle, Project, Resolution};
use std::{error::Error, path::Path, process::Command, sync::atomic::AtomicBool};
use video_exporter::{export, plan_frame, Encoders};

#[test]
fn dj_mp4_mux_uses_the_same_samples_as_preview_and_bypass_preserves_dry(
) -> Result<(), Box<dyn Error>> {
    let encoders = Encoders::detect()?;
    let dir = tempfile::tempdir()?;
    let wav = dir.path().join("club-fixture.wav");
    let make = Command::new(encoders.sidecar.ffmpeg_path())
        .args(["-v","error","-f","lavfi","-i",
            r"aevalsrc=0.72*sin(2*PI*62*t)*exp(-36*mod(t\,0.20))+0.20*sin(2*PI*540*t):s=48000:d=0.50",
            "-ac","2","-c:a","pcm_s16le"])
        .arg(&wav)
        .output()?;
    assert!(
        make.status.success(),
        "{}",
        String::from_utf8_lossy(&make.stderr)
    );

    let mut project = Project::default();
    project.audio_settings.track = Some(wav.to_string_lossy().into_owned());
    project.audio_settings.dj = Some(DjSettings {
        enabled: true,
        style: DjStyle::Nonstop,
        intensity: 90,
        controls: None,
    });
    project.compositions[0].duration_ms = 500;
    project.compositions[0].frame_rate = 30.0;
    let source = load_file(&wav)?.audio;
    let wet = dj::prepare(source.samples(), &project.audio_settings, || false)?.unwrap();
    let baseline = AudioFrameTable::compute(&source)?;
    // Same project and sample index, different actual analysis for its visuals.
    assert_ne!(
        plan_frame(&project, 3, Some(&baseline))?.globals.spectrum,
        plan_frame(&project, 3, Some(&wet.spectrum))?
            .globals
            .spectrum
    );
    let mut config = project.export_config.clone();
    config.resolution = Resolution::Hd720p;
    config.fps = 30;
    config.lossless_audio = true;
    config.include_audio = true;
    let render = |p: Project, path: &Path| {
        let mut output = config.clone();
        output.output_path = Some(path.to_string_lossy().into_owned());
        export(p, output, &encoders, &AtomicBool::new(false), |_, _| {})
    };
    let read = |path: &Path| -> Result<Vec<f32>, Box<dyn Error>> {
        let decoded = Command::new(encoders.sidecar.ffmpeg_path())
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-map", "0:a:0", "-f", "f32le", "pipe:1"])
            .output()?;
        assert!(
            decoded.status.success(),
            "{}",
            String::from_utf8_lossy(&decoded.stderr)
        );
        Ok(decoded
            .stdout
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect())
    };
    let wet_path = dir.path().join("wet.mp4");
    render(project.clone(), &wet_path)?;
    project.audio_settings.dj.as_mut().unwrap().enabled = false;
    let dry_path = dir.path().join("bypass.mp4");
    render(project, &dry_path)?;
    let (encoded_wet, encoded_dry) = (read(&wet_path)?, read(&dry_path)?);
    assert_eq!(encoded_wet.len(), 48_000);
    assert_eq!(encoded_dry.len(), 48_000);
    let max_error = |a: &[f32], b: &[f32]| {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    };
    let wet_error = max_error(&encoded_wet, &wet.samples);
    let dry_error = max_error(&encoded_dry, source.samples());
    let delta = max_error(&encoded_wet, &encoded_dry);
    eprintln!("DJ MP4: DSP delta={delta:.4}, wet sample error={wet_error:.8}, bypass error={dry_error:.8}");
    assert!(wet_error < 0.00002);
    assert!(dry_error < 0.00002);
    assert!(
        delta > 0.03,
        "DJ settings must measurably change the rendered audio"
    );
    Ok(())
}
