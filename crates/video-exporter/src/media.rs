use super::*;
use render_engine::{graph::FramePlan, media::*, Background, Media};
use std::{collections::HashMap, sync::Arc, time::Duration};

#[derive(Clone, Copy, PartialEq)]
enum Playback {
    Once,
    LegacyBackground,
    SceneLoop,
}

enum Asset {
    Image(Arc<ImageTexture>),
    Video {
        decoder: Box<ExportDecoder>,
        textures: Nv12Textures,
        start_ms: u32,
        scene_loop: bool,
        uploaded: Option<u64>,
    },
}

pub(crate) struct Sources {
    assets: HashMap<String, Asset>,
    background: Option<String>,
    loop_overlay: Option<String>,
    center_image: Option<String>,
    depth: Option<String>,
    fps: u32,
}
impl Sources {
    pub fn open(
        project: &mut Project,
        sidecar: &FfmpegSidecar,
        gpu: &crate::gpu::Gpu,
        duration: u32,
        cancel: &AtomicBool,
    ) -> Result<Self, AppError> {
        let fps = project.export_config.fps;
        let mut cache = ImageAssetManager::new(Default::default())?;
        let mut assets = HashMap::new();
        let mut load = |path: &str,
                        image: bool,
                        start_ms: u32,
                        length: u64,
                        playback: Playback|
         -> Result<String, AppError> {
            check_cancel(cancel)?;
            let key = format!("export-asset-{}", assets.len());
            let asset = if image {
                cache.request_layer(&key, ImageSource::scene(path)?)?;
                loop {
                    check_cancel(cancel)?;
                    cache.poll();
                    match cache.status(&key) {
                        Some(ImageStatus::Ready) => break,
                        Some(ImageStatus::Failed(e)) => return Err(e),
                        Some(ImageStatus::Loading) => std::thread::sleep(Duration::from_millis(2)),
                        None => return Err(error("image request disappeared")),
                    }
                }
                Asset::Image(
                    cache
                        .upload_layer(&key, &gpu.device, &gpu.queue)?
                        .ok_or_else(|| error("image upload failed"))?,
                )
            } else {
                let source = VideoSource::scene(path)?;
                let scene_loop = playback == Playback::SceneLoop;
                let decoder = if scene_loop {
                    ExportDecoder::open_scene_loop(sidecar.clone(), source, length)?
                } else {
                    let open = if playback == Playback::LegacyBackground {
                        ExportDecoder::open_looped
                    } else {
                        ExportDecoder::open
                    };
                    open(sidecar.clone(), source, FrameRate::new(fps, 1)?, length)?
                };
                let textures =
                    Nv12Textures::new(&gpu.device, decoder.info().width, decoder.info().height)?;
                Asset::Video {
                    decoder: Box::new(decoder),
                    textures,
                    start_ms,
                    scene_loop,
                    uploaded: None,
                }
            };
            assets.insert(key.clone(), asset);
            Ok(key)
        };
        let depth = project
            .depth_path()
            .map(|p| load(p, true, 0, duration.into(), Playback::Once))
            .transpose()?;
        let background = project
            .quick_metadata
            .active_background_path()
            .map(|path| {
                if project.quick_metadata.active_loop_background().is_some() {
                    return load(path, false, 0, duration.into(), Playback::SceneLoop);
                }
                let ext = path
                    .split(['?', '#'])
                    .next()
                    .unwrap_or(path)
                    .to_ascii_lowercase();
                load(
                    path,
                    [".png", ".jpg", ".jpeg", ".webp"]
                        .iter()
                        .any(|s| ext.ends_with(s)),
                    0,
                    duration.into(),
                    Playback::LegacyBackground,
                )
            })
            .transpose()?;
        let loop_overlay = project
            .quick_metadata
            .active_loop_overlay()
            .map(|clip| {
                if project
                    .quick_metadata
                    .active_loop_background()
                    .is_some_and(|b| b.source == clip.source)
                {
                    if let Some(key) = &background {
                        return Ok(key.clone());
                    }
                }
                load(&clip.source, false, 0, duration.into(), Playback::SceneLoop)
            })
            .transpose()?;
        let center_image = project
            .quick_metadata
            .center_image
            .as_ref()
            .map(|image| load(&image.source, true, 0, duration.into(), Playback::Once))
            .transpose()?;
        for layer in project.compositions.iter_mut().flat_map(|c| &mut c.layers) {
            if layer.visible
                && layer.start_ms < duration
                && matches!(layer.kind, LayerKind::Image | LayerKind::Video)
            {
                let path = layer
                    .source_id
                    .as_deref()
                    .ok_or_else(|| error(format!("missing source for {}", layer.name)))?;
                // Include the final visible sample on an inclusive layer interval.
                let length = u64::from(layer.end_ms.min(duration) - layer.start_ms)
                    + u64::from(1000u32.div_ceil(fps));
                layer.source_id = Some(load(
                    path,
                    layer.kind == LayerKind::Image,
                    layer.start_ms,
                    length,
                    Playback::Once,
                )?);
            }
        }
        Ok(Self {
            assets,
            background,
            loop_overlay,
            center_image,
            depth,
            fps,
        })
    }

    pub fn frame(
        &mut self,
        queue: &wgpu::Queue,
        plan: &FramePlan,
        index: u32,
    ) -> Result<FrameInputs<'_>, AppError> {
        let mut inputs = FrameInputs::default();
        let visible: std::collections::HashSet<_> = plan
            .draws
            .iter()
            .chain(plan.pre_comps.iter().flat_map(|c| &c.draws))
            .filter_map(|d| d.source_id.as_deref())
            .collect();
        for (key, asset) in &mut self.assets {
            let background = self.background.as_ref() == Some(key);
            let center = self.center_image.as_ref() == Some(key);
            let overlay = self.loop_overlay.as_ref() == Some(key);
            if !background
                && !overlay
                && !center
                && self.depth.as_ref() != Some(key)
                && !visible.contains(key.as_str())
            {
                continue;
            }
            let view = match asset {
                Asset::Image(img) => Media::Image(&img.view),
                Asset::Video {
                    decoder,
                    textures,
                    start_ms,
                    scene_loop,
                    uploaded,
                } => {
                    let first = (u64::from(*start_ms) * u64::from(self.fps)).div_ceil(1000);
                    let sample = if *scene_loop {
                        decoder.frame_rate().loop_sample(plan.text_time_ms)
                    } else {
                        u64::from(index) - first
                    };
                    if *uploaded != Some(sample) {
                        let frame = decoder.frame(sample)?;
                        textures.upload(queue, &frame.y, &frame.uv)?;
                        *uploaded = Some(sample);
                    }
                    Media::Video(textures)
                }
            };
            if background {
                inputs.background = Background::Media(view);
            }
            if overlay {
                inputs
                    .media
                    .insert(render_engine::graph::LOOP_OVERLAY.into(), view);
            } else if center {
                if let Media::Image(view) = view {
                    inputs.center_image = Some(view);
                }
            } else if !background {
                inputs.media.insert(key.clone(), view);
            }
        }
        if let (Background::Media(Media::Image(image)), Some(Media::Image(depth))) = (
            inputs.background,
            self.depth.as_ref().and_then(|k| inputs.media.remove(k)),
        ) {
            inputs.background = Background::Parallax {
                image,
                depth,
                offset: plan.parallax_offset(),
            };
        }
        Ok(inputs)
    }
}
