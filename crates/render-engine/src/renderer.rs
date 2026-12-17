use crate::{
    graph::{FramePlan, LayerDraw},
    pipelines::{self, Stage},
    pool::TexturePool,
};
use project_schema::{AppError, BlendMode, LayerKind};
use std::{collections::HashMap, num::NonZeroU64, path::Path};
use wgpu::*;

#[derive(Clone, Copy)]
pub enum Media<'a> {
    Image(&'a TextureView),
    Video(&'a media_decoder::Nv12Textures),
}

#[derive(Clone, Copy, Default)]
pub enum Background<'a> {
    #[default]
    Mood,
    Media(Media<'a>),
    Parallax {
        image: &'a TextureView,
        depth: &'a TextureView,
        offset: [f32; 2],
    },
    Procedural {
        strength: f32,
    },
}

#[derive(Clone, Copy)]
pub struct PostFx {
    pub bloom: f32,
    pub threshold: f32,
    pub radius: f32,
    pub aberration: f32,
    pub vignette: f32,
    pub lift: f32,
    pub gain: f32,
    pub saturation: f32,
    pub hue: f32,
}
impl Default for PostFx {
    fn default() -> Self {
        Self {
            bloom: 0.25,
            threshold: 0.7,
            radius: 1.5,
            aberration: 0.0,
            vignette: 0.15,
            lift: 0.0,
            gain: 1.0,
            saturation: 1.0,
            hue: 0.0,
        }
    }
}
#[derive(Default)]
pub struct FrameInputs<'a> {
    pub background: Background<'a>,
    pub center_image: Option<&'a TextureView>,
    /// Keyed by layer source_id, falling back to the layer ID.
    pub media: HashMap<String, Media<'a>>,
    pub fx: PostFx,
}

type Params = [[f32; 4]; 4];
struct Draw {
    stage: Stage,
    target: TextureView,
    inputs: [TextureView; 3],
    params: Params,
    load: LoadOp<Color>,
}
pub struct RenderGraph {
    text: text_karaoke::gpu::TextPass,
    device: Device,
    queue: Queue,
    size: (u32, u32),
    format: TextureFormat,
    scene: TexturePool,
    half: TexturePool,
    quarter: TexturePool,
    globals: Buffer,
    spectrum: Buffer,
    global_group: BindGroup,
    params: Buffer,
    draw_layout: BindGroupLayout,
    layout: PipelineLayout,
    sampler: Sampler,
    fallback: TextureView,
    particles: crate::particles::ParticleField,
    sources: pipelines::Sources,
    pipelines: HashMap<Stage, RenderPipeline>,
    groups: HashMap<[TextureView; 3], BindGroup>,
    hdr: Option<TextureView>,
}

fn buffer(device: &Device, label: &str, size: u64, usage: BufferUsages) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
fn entry(binding: u32, ty: BindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty,
        count: None,
    }
}
fn binding(binding: u32, resource: BindingResource<'_>) -> BindGroupEntry<'_> {
    BindGroupEntry { binding, resource }
}

impl RenderGraph {
    pub fn new(
        device: &Device,
        queue: &Queue,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Result<Self, AppError> {
        if !format.is_srgb() {
            return Err(AppError::validation(
                "output attachment must use an sRGB format",
            ));
        }
        let (scene, half, quarter) = Self::pools(device, width, height)?;
        let uniform = |dynamic, size| BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: NonZeroU64::new(size),
        };
        let global_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("frame globals"),
            entries: &[
                entry(0, uniform(false, 112)),
                entry(
                    1,
                    BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(1048),
                    },
                ),
            ],
        });
        let texture = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        };
        let draw_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("draw inputs"),
            entries: &[
                entry(0, uniform(true, 64)),
                entry(1, texture),
                entry(2, texture),
                entry(3, texture),
                entry(4, BindingType::Sampler(SamplerBindingType::Filtering)),
            ],
        });
        let globals = buffer(device, "time and palette", 112, BufferUsages::UNIFORM);
        let spectrum = buffer(device, "spectrum and beat", 1048, BufferUsages::STORAGE);
        let global_group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &global_layout,
            entries: &[
                binding(0, globals.as_entire_binding()),
                binding(1, spectrum.as_entire_binding()),
            ],
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&global_layout, &draw_layout],
            push_constant_ranges: &[],
        });
        let sources = pipelines::embedded();
        let pipelines = pipelines::compile(device, &layout, format, &sources)?;
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let fallback = device
            .create_texture(&TextureDescriptor {
                label: Some("unused sampler input"),
                size: Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        Ok(Self {
            text: text_karaoke::gpu::TextPass::new(device, queue),
            device: device.clone(),
            queue: queue.clone(),
            size: (width, height),
            format,
            scene,
            half,
            quarter,
            globals,
            spectrum,
            global_group,
            params: buffer(device, "draw uniforms", 256, BufferUsages::UNIFORM),
            draw_layout,
            layout,
            sampler,
            fallback,
            particles: crate::particles::ParticleField::new(device, crate::particles::SOURCE)?,
            sources,
            pipelines,
            groups: HashMap::new(),
            hdr: None,
        })
    }

    fn pools(
        device: &Device,
        w: u32,
        h: u32,
    ) -> Result<(TexturePool, TexturePool, TexturePool), AppError> {
        if w.max(h) > device.limits().max_texture_dimension_2d {
            return Err(AppError::validation("render size exceeds device limits"));
        }
        Ok((
            TexturePool::linear(w, h)?,
            TexturePool::linear(w.div_ceil(2), h.div_ceil(2))?,
            TexturePool::linear(w.div_ceil(4), h.div_ceil(4))?,
        ))
    }
    pub fn resize(&mut self, w: u32, h: u32) -> Result<(), AppError> {
        if self.size != (w, h) {
            (self.scene, self.half, self.quarter) = Self::pools(&self.device, w, h)?;
            self.size = (w, h);
            self.groups.clear();
            self.hdr = None;
        }
        Ok(())
    }
    pub fn set_layer_shader(&mut self, body: Option<&str>) -> Result<(), AppError> {
        let mut candidate = self.sources.clone();
        candidate.insert(
            "layer.wgsl".into(),
            body.unwrap_or(crate::shaders::LAYER_WGSL).into(),
        );
        self.pipelines = pipelines::compile(&self.device, &self.layout, self.format, &candidate)?;
        self.sources = candidate;
        Ok(())
    }
    pub fn reload(
        &mut self,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> Result<(), AppError> {
        let mut candidate = self.sources.clone();
        let mut changed = false;
        for path in paths {
            changed |= pipelines::read_change(path.as_ref(), &mut candidate)?;
        }
        if changed {
            let particles =
                crate::particles::ParticleField::new(&self.device, &candidate["particles.wgsl"])?;
            self.pipelines =
                pipelines::compile(&self.device, &self.layout, self.format, &candidate)?;
            self.particles = particles;
            self.sources = candidate;
        }
        Ok(())
    }
    /// Linear post-FX output for the exporter's GPU colour conversion.
    pub fn hdr_output(&self) -> Option<&TextureView> {
        self.hdr.as_ref()
    }

    /// Submit one frame. The optional viewport clips only the final attachment.
    pub fn render(
        &mut self,
        plan: &FramePlan,
        inputs: &FrameInputs,
        output: &TextureView,
        viewport: Option<(u32, u32, u32, u32)>,
    ) -> Result<(), AppError> {
        self.render_with_timestamps(plan, inputs, output, viewport, None)
    }

    /// Optionally write GPU timestamps to query slots zero and one around all graph passes.
    pub fn render_with_timestamps(
        &mut self,
        plan: &FramePlan,
        inputs: &FrameInputs,
        output: &TextureView,
        viewport: Option<(u32, u32, u32, u32)>,
        timestamps: Option<&QuerySet>,
    ) -> Result<(), AppError> {
        self.render_frame(plan, inputs, Some(output), viewport, timestamps)
    }

    pub fn render_hdr(
        &mut self,
        plan: &FramePlan,
        inputs: &FrameInputs,
    ) -> Result<&TextureView, AppError> {
        self.render_frame(plan, inputs, None, None, None)?;
        self.hdr_output()
            .ok_or_else(|| AppError::new("render_hdr", "missing post-FX output"))
    }

    fn render_frame(
        &mut self,
        plan: &FramePlan,
        inputs: &FrameInputs,
        output: Option<&TextureView>,
        viewport: Option<(u32, u32, u32, u32)>,
        timestamps: Option<&QuerySet>,
    ) -> Result<(), AppError> {
        let mut draws = Vec::new();
        let mut scene = self.scene.acquire_slot(&self.device, 0).back.view.clone();
        let mut other = self.scene.acquire_slot(&self.device, 0).front.view.clone();
        let empty = || {
            [
                self.fallback.clone(),
                self.fallback.clone(),
                self.fallback.clone(),
            ]
        };
        let mut textures = empty();
        let mut params = Params::default();
        match inputs.background {
            Background::Mood => {}
            Background::Procedural { strength } => params[0] = [2.0, strength, 0.0, 0.0],
            Background::Media(Media::Video(v)) => {
                params[0][0] = 1.0;
                // Preserve the old stretch behaviour for legacy video backgrounds.
                params[2] = [1.0, 1.0, 1.0, 0.0];
                if let Some(clip) = &plan.loop_background {
                    let [x, y] =
                        crate::graph::loop_extents(clip, (v.y.width(), v.y.height()), self.size);
                    params[2] = [x, y, clip.opacity, 0.0];
                }
                textures[0] = v.y_view.clone();
                textures[1] = v.uv_view.clone();
            }
            Background::Media(Media::Image(v)) => {
                params[0][0] = 3.0;
                textures[0] = v.clone();
            }
            Background::Parallax {
                image,
                depth,
                offset,
            } => {
                params[0] = [4.0, offset[0], offset[1], 0.0];
                textures[0] = image.clone();
                textures[1] = depth.clone();
            }
        }
        let target_aspect = self.size.0 as f32 / self.size.1 as f32;
        params[3][1] = target_aspect;
        params[0][3] = if plan.background_cover { 1.0 } else { 0.0 };
        if let (Some(image), Some(settings)) = (inputs.center_image, &plan.center_image) {
            textures[2] = image.clone();
            // Both passes use the same half-edge/radius in shorter-side units.
            params[3][2] = f32::from(settings.size_percent) / 200.0;
            params[3][0] = match settings.shape {
                project_schema::CenterImageShape::Square => 1.0,
                project_schema::CenterImageShape::RoundedSquare => 2.0,
                project_schema::CenterImageShape::Circle => 3.0,
            };
        }
        draws.push(Draw {
            stage: Stage::Background,
            target: scene.clone(),
            inputs: textures,
            params,
            load: LoadOp::Clear(Color::BLACK),
        });
        if let Some(fx) = &plan.scene_fx {
            // Two unused scalar slots in the existing Scene draw, not a new GPU pass.
            let [body, presence] = plan.globals.mid_peaks();
            let mut textures = empty();
            textures[0] = scene.clone();
            draws.push(Draw {
                stage: Stage::Scene,
                target: other.clone(),
                inputs: textures,
                params: [
                    [
                        match fx.visualizer {
                            project_schema::Visualizer::RadialBars => 0.,
                            project_schema::Visualizer::SilkOscilloscope => 1.,
                            project_schema::Visualizer::DotMatrix3d => 2.,
                            project_schema::Visualizer::LiquidWave => 3.,
                            project_schema::Visualizer::VinylVu => 4.,
                            project_schema::Visualizer::EcgRing => 5.,
                            project_schema::Visualizer::EcgLine => 6.,
                            project_schema::Visualizer::RadialSpikes => 7.,
                            project_schema::Visualizer::DualMirrorWave => 8.,
                            project_schema::Visualizer::OrbitPulseRing => 9.,
                            project_schema::Visualizer::NeonCrown => 10.,
                            project_schema::Visualizer::PrismHud => 11.,
                            project_schema::Visualizer::FrostLotus => 12.,
                            project_schema::Visualizer::SkylineFm => 13.,
                            project_schema::Visualizer::DuneEcho => 14.,
                            project_schema::Visualizer::EclipseTransit => 15.,
                            project_schema::Visualizer::JadeCascade => 16.,
                            project_schema::Visualizer::TidalHelix => 17.,
                            project_schema::Visualizer::VoltageGate => 18.,
                            project_schema::Visualizer::StereoDrift => 19.,
                            project_schema::Visualizer::PolarCompass => 20.,
                            project_schema::Visualizer::VioletVortex => 21.,
                            project_schema::Visualizer::SynthwaveHighway => 22.,
                            project_schema::Visualizer::CrystalForest => 23.,
                            project_schema::Visualizer::NeonMonoliths => 24.,
                            project_schema::Visualizer::VolcanicResonance => 25.,
                            project_schema::Visualizer::CelestialIslands => 26.,
                            project_schema::Visualizer::OrbitRelay => 27.,
                            project_schema::Visualizer::IrisWeave => 28.,
                            project_schema::Visualizer::CapsuleRail => 29.,
                            project_schema::Visualizer::MirrorSteps => 30.,
                            project_schema::Visualizer::SatinDelta => 31.,
                            project_schema::Visualizer::PhaseScope => 32.,
                            project_schema::Visualizer::NovaDust => 33.,
                            project_schema::Visualizer::PhotonMesh => 34.,
                            project_schema::Visualizer::StudioFive => 35.,
                            project_schema::Visualizer::QuietWings => 36.,
                        },
                        fx.bars as f32,
                        fx.atmosphere.map_or(0., |a| a as u32 as f32 + 1.),
                        if fx.stage_lights { 1. } else { 0. },
                    ],
                    [params[3][2], fx.wind, body, presence],
                    [fx.position[0], fx.position[1], fx.scale, fx.opacity],
                    // Actual tile shape from the background pass (0 if not loaded).
                    [plan.scene_pulse, fx.kick, params[3][0], target_aspect],
                ],
                load: LoadOp::Clear(Color::BLACK),
            });
            std::mem::swap(&mut scene, &mut other);
            if fx.particles.is_some() {
                draws.push(Draw {
                    stage: Stage::Particles,
                    target: scene.clone(),
                    inputs: empty(),
                    params: Params::default(),
                    load: LoadOp::Load,
                });
            }
        }
        let camera = plan.scene_fx.as_ref().map_or([0.; 4], |fx| {
            [plan.composition_progress, fx.pan, fx.zoom, fx.kick]
        });
        if plan.transition[0] > 0. || camera[1..].iter().any(|&value| value != 0.) {
            let mut textures = empty();
            textures[0] = scene.clone();
            draws.push(Draw {
                stage: Stage::Director,
                target: other.clone(),
                inputs: textures,
                params: [
                    plan.transition,
                    [0.; 4],
                    camera,
                    [plan.transition_intensity, plan.scene_pulse, 0., 0.],
                ],
                load: LoadOp::Clear(Color::BLACK),
            });
            std::mem::swap(&mut scene, &mut other);
        }
        let mut completed = HashMap::new();
        for comp in &plan.pre_comps {
            let pair = self.scene.acquire_slot(&self.device, comp.slot);
            let mut current = pair.back.view.clone();
            let mut scratch = pair.front.view.clone();
            let first = draws.len();
            schedule_layers(
                &comp.draws,
                &completed,
                inputs,
                &self.fallback,
                true,
                &mut current,
                &mut scratch,
                &mut draws,
            )?;
            if let Some(first_draw) = draws.get_mut(first) {
                first_draw.load = LoadOp::Clear(Color::TRANSPARENT);
                first_draw.inputs[2] = self.fallback.clone();
                completed.insert(comp.slot, current);
            } else {
                completed.insert(comp.slot, self.fallback.clone());
            }
        }
        // A looping overlay sits above the scene/particles and below manual layers
        // and text. Reuse their NV12 and blend pipelines, with no extra pass when off.
        if let (Some(clip), Some(Media::Video(video))) = (
            &plan.loop_overlay,
            inputs.media.get(crate::graph::LOOP_OVERLAY),
        ) {
            let scale =
                crate::graph::loop_extents(clip, (video.y.width(), video.y.height()), self.size);
            let layer = LayerDraw {
                layer_id: crate::graph::LOOP_OVERLAY.to_owned(),
                source_id: None,
                source_slot: None,
                start_ms: 0,
                composition_id: String::new(),
                composition_size: self.size,
                transform: crate::uniforms::TransformUniform {
                    scale,
                    opacity: clip.opacity,
                    ..Default::default()
                },
                kind: LayerKind::Video,
                blend: crate::graph::LayerBlend {
                    mode: clip.blend_mode,
                },
                color: [0.; 4],
            };
            schedule_layers(
                &[layer],
                &completed,
                inputs,
                &self.fallback,
                false,
                &mut scene,
                &mut other,
                &mut draws,
            )?;
        }
        schedule_layers(
            &plan.draws,
            &completed,
            inputs,
            &self.fallback,
            false,
            &mut scene,
            &mut other,
            &mut draws,
        )?;
        let half = self.half.acquire_slot(&self.device, 0);
        let bright = half.back.view.clone();
        let bloom = half.front.view.clone();
        let quarter = self.quarter.acquire_slot(&self.device, 0).back.view.clone();
        let fx = inputs.fx;
        let mut fx_params = [
            [fx.bloom, fx.threshold, fx.radius, fx.aberration],
            [fx.vignette, fx.lift, fx.gain, fx.saturation],
            [0.0; 4],
            [fx.hue, 0.0, 0.0, 0.0],
        ];
        for (stage, source, aux, target) in [
            (Stage::Down, &scene, &self.fallback, &bright),
            (Stage::Down, &bright, &self.fallback, &quarter),
            (Stage::Up, &quarter, &self.fallback, &bloom),
            (Stage::Post, &scene, &bloom, &other),
        ]
        .into_iter()
        .chain(output.map(|view| (Stage::Output, &other, &self.fallback, view)))
        {
            draws.push(Draw {
                stage,
                target: target.clone(),
                inputs: [source.clone(), aux.clone(), self.fallback.clone()],
                params: fx_params,
                load: LoadOp::Clear(Color::TRANSPARENT),
            });
            fx_params[0][1] = 0.0;
        }
        self.submit(plan, draws, viewport, timestamps)?;
        self.hdr = Some(other);
        Ok(())
    }

    fn submit(
        &mut self,
        plan: &FramePlan,
        draws: Vec<Draw>,
        viewport: Option<(u32, u32, u32, u32)>,
        timestamps: Option<&QuerySet>,
    ) -> Result<(), AppError> {
        let stride = 64usize
            .next_multiple_of(self.device.limits().min_uniform_buffer_offset_alignment as usize);
        let size = draws
            .len()
            .checked_mul(stride)
            .filter(|n| {
                *n <= u32::MAX as usize && *n as u64 <= self.device.limits().max_buffer_size
            })
            .ok_or_else(|| AppError::validation("too many draws for the device uniform buffer"))?;
        if size as u64 > self.params.size() {
            self.params = buffer(
                &self.device,
                "draw uniforms",
                size as u64,
                BufferUsages::UNIFORM,
            );
            self.groups.clear();
        }
        let mut bytes = vec![0u8; size];
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if let Some((fx, species)) = plan
            .scene_fx
            .as_ref()
            .and_then(|fx| fx.particles.map(|s| (fx, s)))
        {
            let g = &plan.globals;
            let mut tint = g.palette.primary;
            tint[3] = g.time.aspect_ratio;
            self.particles.simulate(
                &mut encoder,
                &self.queue,
                [
                    [
                        g.time.time_ms * 0.001,
                        g.beat.bass,
                        fx.wind,
                        species as u32 as f32,
                    ],
                    tint,
                    g.palette.accent,
                ],
            );
        }
        let text = self.text.prepare(
            &self.device,
            &self.queue,
            &mut encoder,
            &plan.lyric_document,
            &plan.title_blocks,
            &plan.title,
            plan.title_layout,
            plan.text_time_ms,
            plan.globals.beat.onset,
            self.size.0,
            self.size.1,
        )?;
        let mut text_drawn = false;
        let mut used = std::collections::HashSet::new();
        for (index, draw) in draws.iter().enumerate() {
            if draw.stage == Stage::Down && !text_drawn {
                if let Some((group, count)) = &text {
                    self.text.draw(&mut encoder, &draw.inputs[0], group, *count);
                }
                text_drawn = true;
            }
            let offset = index * stride;
            bytes[offset..offset + 64].copy_from_slice(bytemuck::bytes_of(&draw.params));
            used.insert(draw.inputs.clone());
            let group = self.groups.entry(draw.inputs.clone()).or_insert_with(|| {
                self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("draw resources"),
                    layout: &self.draw_layout,
                    entries: &[
                        binding(
                            0,
                            BindingResource::Buffer(BufferBinding {
                                buffer: &self.params,
                                offset: 0,
                                size: NonZeroU64::new(64),
                            }),
                        ),
                        binding(1, BindingResource::TextureView(&draw.inputs[0])),
                        binding(2, BindingResource::TextureView(&draw.inputs[1])),
                        binding(3, BindingResource::TextureView(&draw.inputs[2])),
                        binding(4, BindingResource::Sampler(&self.sampler)),
                    ],
                })
            });
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("render graph"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &draw.target,
                    resolve_target: None,
                    ops: Operations {
                        load: draw.load,
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: timestamps
                    .filter(|_| index == 0 || index + 1 == draws.len())
                    .map(|query_set| RenderPassTimestampWrites {
                        query_set,
                        beginning_of_pass_write_index: (index == 0).then_some(0),
                        end_of_pass_write_index: (index + 1 == draws.len()).then_some(1),
                    }),
                occlusion_query_set: None,
            });
            if draw.stage == Stage::Output {
                if let Some((x, y, w, h)) = viewport {
                    pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
                    pass.set_scissor_rect(x, y, w, h);
                }
            }
            if draw.stage == Stage::Particles {
                self.particles.draw(&mut pass);
                continue;
            }
            pass.set_pipeline(&self.pipelines[&draw.stage]);
            pass.set_bind_group(0, &self.global_group, &[]);
            pass.set_bind_group(1, &*group, &[offset as u32]);
            pass.draw(0..3, 0..1);
        }
        self.groups.retain(|k, _| used.contains(k));
        let globals = [
            bytemuck::bytes_of(&plan.globals.time),
            bytemuck::bytes_of(&plan.globals.palette),
        ]
        .concat();
        self.queue.write_buffer(&self.globals, 0, &globals);
        self.queue
            .write_buffer(&self.spectrum, 0, &plan.globals.spectrum_bytes());
        self.queue.write_buffer(&self.params, 0, &bytes);
        self.queue.submit([encoder.finish()]);
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn schedule_layers(
    layers: &[LayerDraw],
    completed: &HashMap<usize, TextureView>,
    inputs: &FrameInputs,
    fallback: &TextureView,
    transparent: bool,
    current: &mut TextureView,
    scratch: &mut TextureView,
    draws: &mut Vec<Draw>,
) -> Result<(), AppError> {
    for layer in layers {
        let mut textures = [fallback.clone(), fallback.clone(), fallback.clone()];
        let mut params = Params::default();
        match layer.kind {
            LayerKind::PreComp => {
                textures[0] = layer
                    .source_slot
                    .and_then(|s| completed.get(&s))
                    .ok_or_else(|| AppError::validation("missing pre-comp output"))?
                    .clone();
                params[0][0] = 1.0;
                params[3][3] = 1.0;
            }
            LayerKind::Video | LayerKind::Image => match inputs
                .media
                .get(layer.source_id.as_deref().unwrap_or(&layer.layer_id))
            {
                Some(Media::Video(v)) => {
                    textures[0] = v.y_view.clone();
                    textures[1] = v.uv_view.clone();
                    params[0][0] = 2.0;
                }
                Some(Media::Image(v)) => {
                    textures[0] = (*v).clone();
                    params[0][0] = 1.0;
                }
                None => continue,
            },
            LayerKind::Shape => {}
            _ => continue,
        }
        let t = layer.transform;
        params[1] = layer.color;
        params[2] = [
            t.translation[0] / layer.composition_size.0.max(1) as f32,
            t.translation[1] / layer.composition_size.1.max(1) as f32,
            t.scale[0],
            t.scale[1],
        ];
        params[3][0] = t.rotation;
        params[3][1] = t.opacity;
        let mut stage = Stage::layer(layer.blend.mode);
        let mut load = LoadOp::Load;
        if layer.blend.mode == BlendMode::Overlay
            || (transparent && layer.blend.mode == BlendMode::Multiply)
        {
            textures[2] = current.clone();
            std::mem::swap(current, scratch);
            params[3][2] = if layer.blend.mode == BlendMode::Multiply {
                2.0
            } else {
                1.0
            };
            stage = Stage::Overlay;
            load = LoadOp::Clear(Color::TRANSPARENT);
        }
        draws.push(Draw {
            stage,
            target: current.clone(),
            inputs: textures,
            params,
            load,
        });
    }
    Ok(())
}
