//! Refresh the static Viz cards after changing a master or its shader:
//! cargo run --locked -p render-engine --example master_previews
//! This offline tool uses the normal preview graph, not user media or an editor session.

use audio_engine::{AudioFrame, AudioFrameTable};
use image::{imageops, RgbaImage};
use media_decoder::{ImageAssetManager, ImageSource, ImageStatus};
use project_schema::{MoodPalette, Project, SceneFx};
use render_engine::{graph::plan_frame, Background, FrameInputs, Media, RenderGraph};
use std::{
    error::Error,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use wgpu::*;

#[derive(serde::Deserialize)]
struct Master {
    moods: Vec<String>,
    scene: SceneFx,
    background: Option<String>,
}

const FRAME: u32 = 96;
// Render at 2x to retain fine radial lines at small card sizes.
const W: u32 = 384;
const H: u32 = 216;

// Give every master the same deterministic, full-band sample so its silhouette
// and accents can be compared without loading a song or touching user settings.
fn demo_beat() -> AudioFrameTable {
    let bands: Vec<_> = (0..256)
        .map(|i| {
            let t = i as f32;
            let contour =
                (0.073 * t).sin() + 0.7 * (0.18 * t - 1.1).sin() + 0.43 * (0.37 * t).cos();
            let detail = ((i * 89) % 113) as f32 / 113.0;
            (0.43 + 0.22 * contour + 0.35 * detail - 0.00072 * t).clamp(0.04, 1.0)
        })
        .collect();
    let frames = (0..=FRAME as usize)
        .map(|frame_index| AudioFrame {
            frame_index,
            bands: bands.clone(),
            sub_bass: 0.74,
            bass: 0.83,
            mid: 0.62,
            high: 0.48,
            rms: 0.58,
            beat_onset: if frame_index == FRAME as usize {
                0.9
            } else {
                0.0
            },
        })
        .collect();
    AudioFrameTable {
        fps: 60,
        sample_rate: 48_000,
        fft_size: 2048,
        band_count: 256,
        frames,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let catalog = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/presets");
    let out = catalog.with_file_name("master-previews");
    let masters: Vec<Master> =
        serde_json::from_slice(&std::fs::read(catalog.join("masters.json"))?)?;
    let moods: Vec<MoodPalette> =
        serde_json::from_slice(&std::fs::read(catalog.join("moods.json"))?)?;
    let instance = Instance::new(&InstanceDescriptor {
        backends: if cfg!(windows) {
            Backends::DX12
        } else {
            Backends::PRIMARY
        },
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
        .ok_or("No GPU for generating master previews")?;
    eprintln!(
        "Rendering {} masters on {}",
        masters.len(),
        adapter.get_info().name
    );
    let (device, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None))?;
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut graph = RenderGraph::new(&device, &queue, W, H, format)?;
    let output = device.create_texture(&TextureDescriptor {
        size: Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        format,
        label: Some("master preview"),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        view_formats: &[],
    });
    let view = output.create_view(&Default::default());
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(W * H * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut images = ImageAssetManager::new(Default::default())?;
    let audio = demo_beat();
    std::fs::create_dir_all(&out)?;
    for master in masters {
        let id = &master.scene.preset;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err("Expected a safe master ID".into());
        }
        let path = out.join(format!("{id}.webp"));
        let mut project = Project::default();
        project.compositions[0].frame_rate = 60.;
        project.quick_metadata.song_title.clear();
        project.mood_palette = moods
            .iter()
            .find(|m| Some(&m.name) == master.moods.first())
            .ok_or("Missing default mood")?
            .clone();
        project.scene_fx = Some(master.scene);
        let mut inputs = FrameInputs::default();
        let image;
        if let Some(src) = master.background {
            if !src.starts_with("builtin-scene://") {
                return Err("Expected built-in backdrop".into());
            }
            images.request_layer("bg", ImageSource::scene(&src)?)?;
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                images.poll();
                match images.status("bg") {
                    Some(ImageStatus::Ready) => break,
                    Some(ImageStatus::Failed(err)) => return Err(err.into()),
                    _ if Instant::now() >= deadline => return Err("Image decode timed out".into()),
                    _ => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            image = images
                .upload_layer("bg", &device, &queue)?
                .ok_or("Missing decoded texture")?;
            project.quick_metadata.background_media = Some(src);
            project.quick_metadata.background_cover = true;
            inputs.background = Background::Media(Media::Image(&image.view));
        }
        graph.render(
            &plan_frame(&project, FRAME, Some(&audio))?,
            &inputs,
            &view,
            None,
        )?;
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            output.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &read,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 4),
                    rows_per_image: None,
                },
            },
            output.size(),
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        read.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(Maintain::Wait);
        rx.recv()??;
        let frame = RgbaImage::from_raw(W, H, read.slice(..).get_mapped_range().to_vec())
            .ok_or("Invalid GPU frame")?;
        read.unmap();
        imageops::resize(&frame, W / 2, H / 2, imageops::FilterType::Lanczos3).save(path)?;
    }
    Ok(())
}
