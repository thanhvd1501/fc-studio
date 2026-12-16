use super::*;
use project_schema::{AspectRatio, Resolution};

#[test]
#[ignore = "requires Windows DX12 and FFmpeg with UHD encoding"]
fn inspector_batch() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let queue = RenderQueue::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut project = Project::default();
    project.compositions[0].duration_ms = 400;
    project.compositions[0].layers.push(project_schema::Layer {
        end_ms: 400,
        ..Default::default()
    });
    project.layer_shader = Some(render_engine::shaders::LAYER_WGSL.into());
    project
        .lyric_document
        .lines
        .push(project_schema::LyricLine {
            id: "demo".into(),
            text: "Ánh sáng".into(),
            start_ms: 0,
            end_ms: 400,
            words: vec![],
        });
    let outputs = [
        (Resolution::Uhd4K, AspectRatio::Landscape16x9, "3840x2160"),
        (
            Resolution::FullHd1080p,
            AspectRatio::Portrait9x16,
            "1080x1920",
        ),
    ];
    {
        let mut jobs = queue.jobs.0.lock().map_err(|_| "queue unavailable")?;
        for (id, (resolution, aspect_ratio, name)) in outputs.into_iter().enumerate() {
            let tx = tx.clone();
            let mut config = project.export_config.clone();
            config.resolution = resolution;
            config.aspect_ratio = aspect_ratio;
            config.fps = 10;
            config.output_path = Some(
                dir.path()
                    .join(format!("{name}.mp4"))
                    .to_string_lossy()
                    .into_owned(),
            );
            jobs.pending.push_back(Job {
                id: id as u32,
                project: project.clone(),
                config,
                cancel: Arc::new(AtomicBool::new(false)),
                events: Channel::new(move |body| {
                    if let InvokeResponseBody::Raw(bytes) = body {
                        if bytes[0] >= 2 {
                            let _ = tx.send(bytes);
                        }
                    }
                    Ok(())
                }),
            });
        }
        queue.jobs.1.notify_one();
    }
    let probe = render_engine::media::FfmpegSidecar::discover()?;
    for (id, (_, _, name)) in outputs.into_iter().enumerate() {
        let bytes = rx.recv_timeout(Duration::from_secs(120))?;
        assert_eq!(bytes[0], 2, "{}", String::from_utf8_lossy(&bytes[13..]));
        assert_eq!(&bytes[1..5], &(id as u32).to_le_bytes());
        let out = std::process::Command::new(probe.ffprobe_path())
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0:s=x",
            ])
            .arg(dir.path().join(format!("{name}.mp4")))
            .output()?;
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), name);
    }
    Ok(())
}
