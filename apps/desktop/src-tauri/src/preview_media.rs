use project_schema::{AppError, LayerKind};
use render_engine::{graph::FramePlan, media::*, Background, FrameInputs, Media};
use std::{collections::HashMap, sync::Arc};

enum Asset {
    Image(Option<Arc<ImageTexture>>),
    Video {
        decoder: PreviewDecoder,
        textures: Nv12Textures,
        uploaded: Option<u64>,
        requested: Option<(u32, u64)>,
    },
    Failed(AppError),
}
struct Slot {
    path: String,
    asset: Asset,
}

pub struct PreviewMedia {
    images: ImageAssetManager,
    slots: HashMap<String, Slot>,
}

#[derive(Default)]
pub struct MediaUpdate {
    pub pending: bool,
    pub changed: bool,
}

impl PreviewMedia {
    pub fn new() -> Result<Self, AppError> {
        Ok(Self {
            images: ImageAssetManager::new(Default::default())?,
            slots: HashMap::new(),
        })
    }

    fn open(
        &mut self,
        key: &str,
        path: &str,
        image: bool,
        looped: bool,
        device: &wgpu::Device,
    ) -> Result<Asset, AppError> {
        if image {
            self.images.request_layer(key, ImageSource::scene(path)?)?;
            return Ok(Asset::Image(None));
        }
        let source = VideoSource::scene(path)?;
        let decoder = PreviewDecoder::open(FfmpegSidecar::discover()?, source, looped)?;
        let textures = Nv12Textures::new(device, decoder.info().width, decoder.info().height)?;
        Ok(Asset::Video {
            decoder,
            textures,
            uploaded: None,
            requested: None,
        })
    }

    pub fn frame(
        &mut self,
        background: Option<&str>,
        depth: Option<&str>,
        plan: &mut FramePlan,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> (FrameInputs<'_>, Option<AppError>, MediaUpdate) {
        let mut wanted = Vec::new();
        if let Some(image) = &plan.center_image {
            wanted.push(("center-image".into(), image.source.clone(), true, 0, false));
        }
        // Reuse one decoder and one texture when both slots reference the same clip.
        let shared_loop = matches!((&plan.loop_background, &plan.loop_overlay),
            (Some(bg), Some(overlay)) if bg.source == overlay.source);
        if let Some(clip) = plan.loop_overlay.as_ref().filter(|_| !shared_loop) {
            wanted.push((
                render_engine::graph::LOOP_OVERLAY.into(),
                clip.source.clone(),
                false,
                0,
                true,
            ));
        }
        if let Some(d) = depth {
            wanted.push(("depth".into(), d.to_owned(), true, 0, false))
        }
        if let Some(path) = background {
            let ext = path
                .split(['?', '#'])
                .next()
                .unwrap_or(path)
                .to_ascii_lowercase();
            let image = plan.loop_background.is_none()
                && [".png", ".jpg", ".jpeg", ".webp"]
                    .iter()
                    .any(|s| ext.ends_with(s));
            wanted.push(("background".to_string(), path.to_owned(), image, 0, true));
        }
        for layer in plan
            .draws
            .iter_mut()
            .chain(plan.pre_comps.iter_mut().flat_map(|c| &mut c.draws))
        {
            if matches!(layer.kind, LayerKind::Image | LayerKind::Video) {
                let key = format!("layer:{}:{}", layer.composition_id, layer.layer_id);
                if let Some(path) = layer.source_id.replace(key.clone()) {
                    wanted.push((
                        key,
                        path,
                        layer.kind == LayerKind::Image,
                        layer.start_ms,
                        false,
                    ));
                }
            }
        }
        self.slots.retain(|key, slot| {
            let keep = wanted
                .iter()
                .any(|(k, p, _, _, _)| k == key && p == &slot.path);
            if !keep {
                self.images.remove_layer(key);
            }
            keep
        });
        self.images.poll();
        let mut warning = None;
        let mut media_update = MediaUpdate::default();
        let mut critical_error = None;
        for (key, path, image, start, looped) in wanted {
            if !self.slots.contains_key(&key) {
                let asset = self
                    .open(&key, &path, image, looped, device)
                    .unwrap_or_else(Asset::Failed);
                self.slots.insert(key.clone(), Slot { path, asset });
            }
            let update = (|| -> Result<(), AppError> {
                let Some(slot) = self.slots.get_mut(&key) else {
                    return Ok(());
                };
                match &mut slot.asset {
                    Asset::Failed(err) => return Err(err.clone()),
                    Asset::Image(view) if view.is_none() => {
                        if let Some(ImageStatus::Failed(e)) = self.images.status(&key) {
                            return Err(e);
                        }
                        *view = self.images.upload_layer(&key, device, queue)?;
                        media_update.pending |= view.is_none();
                        media_update.changed |= view.is_some();
                    }
                    Asset::Video {
                        decoder,
                        textures,
                        uploaded,
                        requested,
                    } => {
                        let time = plan.time_ms.saturating_sub(start);
                        let index = match *requested {
                            Some((last_time, index)) if last_time == time => index,
                            _ => {
                                let scene_loop = key == render_engine::graph::LOOP_OVERLAY
                                    || (key == "background" && plan.loop_background.is_some());
                                let index = if scene_loop {
                                    let frame = decoder
                                        .info()
                                        .source_frame_rate
                                        .loop_sample(plan.text_time_ms);
                                    decoder.request_frame(frame)?
                                } else {
                                    decoder.request(u64::from(time))?
                                };
                                *requested = Some((time, index));
                                index
                            }
                        };
                        if *uploaded != Some(index) {
                            if let Some(frame) = decoder.newest_frame_shared()? {
                                textures.upload(queue, &frame.y, &frame.uv)?;
                                *uploaded = Some(index);
                                media_update.changed = true;
                            } else if let Some(error) = decoder.last_error()? {
                                return Err(error);
                            } else {
                                media_update.pending = true;
                            }
                        }
                    }
                    _ => {}
                }
                Ok(())
            })();
            if let Err(error) = update {
                if matches!(
                    key.as_str(),
                    "center-image" | "background" | render_engine::graph::LOOP_OVERLAY
                ) {
                    // A missing clip must not erase the rest of the scene.
                    warning.get_or_insert(error);
                } else {
                    critical_error.get_or_insert(error);
                }
            }
        }
        if critical_error.is_some() {
            return (FrameInputs::default(), critical_error, media_update);
        }
        let mut inputs = FrameInputs::default();
        for (key, slot) in &self.slots {
            let media = match &slot.asset {
                Asset::Image(Some(image)) => Media::Image(&image.view),
                Asset::Video {
                    textures,
                    uploaded: Some(_),
                    ..
                } => Media::Video(textures),
                _ => continue,
            };
            if key == "background" {
                inputs.background = Background::Media(media);
                if shared_loop {
                    inputs
                        .media
                        .insert(render_engine::graph::LOOP_OVERLAY.into(), media);
                }
            } else if key == "center-image" {
                if let Media::Image(view) = media {
                    inputs.center_image = Some(view);
                }
            } else {
                inputs.media.insert(key.clone(), media);
            }
        }
        if let (Background::Media(Media::Image(image)), Some(Media::Image(depth))) =
            (inputs.background, inputs.media.remove("depth"))
        {
            inputs.background = Background::Parallax {
                image,
                depth,
                offset: plan.parallax_offset(),
            };
        }
        (inputs, warning, media_update)
    }
}

#[cfg(all(test, target_os = "windows"))]
#[test]
fn loop_video_preview_uses_one_texture_and_pauses_at_the_scrubbed_sample() {
    use project_schema::{BlendMode, LoopVideo, Project, VideoFit};
    use render_engine::graph::{plan_frame, LOOP_OVERLAY};
    use std::time::{Duration, Instant};

    if FfmpegSidecar::discover().is_err() {
        eprintln!("skipped: install the FFmpeg sidecars to run the native preview test");
        return;
    }
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..Default::default()
    });
    let Some(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("skipped: no DX12 adapter");
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    let mut project = Project::default();
    project.compositions[0].duration_ms = 240_000;
    project.compositions[0].frame_rate = 60.;
    let clip = LoopVideo {
        source: "builtin-loop://moonlit-bay.mp4".to_owned(),
        enabled: true,
        fit: VideoFit::Cover,
        scale: 1.,
        opacity: 1.,
        blend_mode: BlendMode::Normal,
    };
    project.quick_metadata.loop_background = Some(clip.clone());
    project.quick_metadata.loop_overlay = Some(LoopVideo {
        blend_mode: BlendMode::Screen,
        opacity: 0.3,
        ..clip
    });
    let mut media = PreviewMedia::new().unwrap();
    let background = project.quick_metadata.active_background_path();
    // Five seconds per loop. Include a far forward scrub and a backward scrub.
    for (index, expected) in [(0, 0), (299, 119), (300, 120), (13215, 5286), (15, 6)] {
        let mut plan = plan_frame(&project, index, None).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let (inputs, error, update) = media.frame(background, None, &mut plan, &device, &queue);
            assert!(error.is_none(), "{error:?}");
            if !update.pending {
                let Background::Media(Media::Video(a)) = inputs.background else {
                    panic!("no video background")
                };
                let Some(Media::Video(b)) = inputs.media.get(LOOP_OVERLAY) else {
                    panic!("no overlay")
                };
                assert!(std::ptr::eq(a, *b));
                break;
            }
            assert!(Instant::now() < deadline, "frame {index} failed to arrive");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(media.slots.len(), 1);
        let Asset::Video { uploaded, .. } = &media.slots["background"].asset else {
            panic!("missing texture")
        };
        assert_eq!(*uploaded, Some(expected));
        let (_, _, paused) = media.frame(background, None, &mut plan, &device, &queue);
        assert!(!paused.pending && !paused.changed);
        queue.submit([]);
    }
    eprintln!("Preview verified on {} (DX12)", adapter.get_info().name);
}
