use project_schema::{CenterImage, CenterImageShape, Project, Resolution};
use std::{error::Error, path::Path, process::Command, sync::atomic::AtomicBool};
use video_exporter::{export, preflight_output, Encoders};

#[test]
fn mp4_export_uses_both_built_in_scene_images() -> Result<(), Box<dyn Error>> {
    let encoders = Encoders::detect()?;
    let temp = tempfile::tempdir()?;
    let mut project = Project::default();
    project.compositions[0].duration_ms = 200;
    project.quick_metadata.background_media = Some("builtin-scene://aurora-lake.webp".into());
    project.quick_metadata.background_cover = true;

    let make = |project: Project, path: &Path| -> Result<Vec<u8>, Box<dyn Error>> {
        preflight_output(path)?;
        let mut config = project.export_config.clone();
        config.resolution = Resolution::Hd720p;
        config.fps = 30;
        config.include_audio = false;
        config.output_path = Some(path.to_string_lossy().into_owned());
        export(project, config, &encoders, &AtomicBool::new(false), |_, _| {})?;
        let decoded = Command::new(encoders.sidecar.ffmpeg_path())
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-vf", "scale=160:90", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
            .output()?;
        assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
        assert_eq!(decoded.stdout.len(), 160 * 90 * 3);
        Ok(decoded.stdout)
    };
    let before = make(project.clone(), &temp.path().join("Ảnh nền.mp4"))?;
    project.quick_metadata.center_image = Some(CenterImage {
        source: "builtin-scene://neon-ridges.webp".into(),
        shape: CenterImageShape::Circle,
        size_percent: 58,
    });
    let after = make(project.clone(), &temp.path().join("two-images.mp4"))?;
    project.quick_metadata.center_image.as_mut().unwrap().size_percent = 18;
    let smaller = make(project, &temp.path().join("small-center.mp4"))?;
    let average_delta = |image: &[u8], x: std::ops::Range<usize>, y: std::ops::Range<usize>| -> f32 {
        let mut sum = 0;
        let mut count = 0;
        for row in y {
            for col in x.clone() {
                let offset = (row * 160 + col) * 3;
                for channel in 0..3 {
                    sum += u32::from(before[offset + channel].abs_diff(image[offset + channel]));
                    count += 1;
                }
            }
        }
        sum as f32 / count as f32
    };
    let inside = average_delta(&after, 70..90, 35..55);
    let outside = average_delta(&after, 3..22, 6..25);
    let edge = average_delta(&after, 95..101, 38..52);
    let exposed = average_delta(&smaller, 95..101, 38..52);
    assert!(average_delta(&smaller, 76..84, 41..49) > 8.0, "smaller photo missing");
    assert!(edge > 4.0 * exposed, "resizing must expose the background: {edge} vs {exposed}");
    eprintln!("Encoded color difference with center photo: {inside:.2} inside, {outside:.2} outside");
    let center = (45 * 160 + 80) * 3;
    eprintln!("Encoded center RGB: {:?} -> {:?}", &before[center..center+3], &after[center..center+3]);
    assert!(inside > 8.0 && inside > outside * 4.0, "missing or incorrectly scoped center photo");
    Ok(())
}

