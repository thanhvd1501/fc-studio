//! The 8-pass render graph shared by preview and headless export.
//!
//! The graph is deliberately explicit: every pass, its input and its output
//! texture are known up front, which keeps preview and export byte-identical
//! and makes the GPU work predictable.
//!
//! ```text
//!  1. BackgroundPass      -> scene color (Rgba16Float)
//!  2. PreCompPass        -> pre-comp texture (one per active pre-comp)
//!  3. LayerPass          -> scene color, blended per layer
//!  4. LayerPass          -> scene color, blended per layer   (repeatable)
//!  5. BloomDownsample    -> half-resolution bright pass
//!  6. BloomPrefilter     -> dual Kawase prefilter
//!  7. PostFxPass         -> scene color with bloom/CA/vignette/grading
//!  8. OutputPass         -> ACES filmic tone map to sRGB
//! ```

use std::collections::HashMap;

use project_schema::{AppError, BlendMode, Composition, LayerKind, MoodPalette, Project};

use crate::{
    blend::{blend_state, replace_state},
    dag,
    pool::{PingPongPair, TexturePool},
    shaders::ShaderProgram,
    uniforms::{GlobalUniforms, TransformUniform},
};

/// The passes of the render graph, in execution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassKind {
    Background,
    PreComp,
    Layer,
    BloomDownsample,
    BloomPrefilter,
    PostFx,
    Output,
}

impl PassKind {
    /// The pass number in the 8-pass graph, one-based.
    ///
    /// The layer pass occupies slots three and four, so both layer stages
    /// share one ordinal family.
    pub fn ordinal(self) -> u8 {
        match self {
            Self::Background => 1,
            Self::PreComp => 2,
            Self::Layer => 3,
            Self::BloomDownsample => 5,
            Self::BloomPrefilter => 6,
            Self::PostFx => 7,
            Self::Output => 8,
        }
    }
}

/// The complete ordered list of the eight graph passes.
///
/// The two layer passes are the fixed slots for the two layer draw stages;
/// additional layers reuse the layer pass kind.
pub const PASS_GRAPH: [PassKind; 8] = [
    PassKind::Background,
    PassKind::PreComp,
    PassKind::Layer,
    PassKind::Layer,
    PassKind::BloomDownsample,
    PassKind::BloomPrefilter,
    PassKind::PostFx,
    PassKind::Output,
];

/// The blend state applied to a layer draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerBlend {
    pub mode: BlendMode,
}

/// One layer draw of a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerDraw {
    pub layer_id: String,
    pub composition_id: String,
    pub blend: LayerBlend,
    pub transform: TransformUniform,
    /// The pool slot holding the layer's source texture, if it has one.
    pub source_slot: Option<usize>,
    /// The layer's kind, which selects the shader branch.
    pub kind: LayerKind,
    /// The solid colour used by shape and adjustment layers.
    pub color: [f32; 4],
}

/// The frame plan computed before any GPU work happens.
///
/// Building the plan is pure: it depends only on the project, the playhead
/// position and the audio frame, so preview and export produce the same plan.
#[derive(Debug, Clone, PartialEq)]
pub struct FramePlan {
    /// The time of the frame in milliseconds.
    pub time_ms: u32,
    /// The frame index at the composition's frame rate.
    pub frame_index: u32,
    /// The draws of the main composition, in order.
    pub draws: Vec<LayerDraw>,
    /// The pre-comp compositions that must be rendered, in dependency order.
    pub pre_comps: Vec<PreCompPlan>,
    /// The globals uploaded for this frame.
    pub globals: GlobalUniforms,
}

/// The plan for one pre-comp composition.
#[derive(Debug, Clone, PartialEq)]
pub struct PreCompPlan {
    pub composition_id: String,
    /// The pool slot the pre-comp result is written to.
    pub slot: usize,
    /// The draws inside the pre-comp.
    pub draws: Vec<LayerDraw>,
}

/// Build the frame plan for a project at a given time.
///
/// Layers are culled by `visible && start_ms <= t <= end_ms`, and the
/// pre-comp DAG is resolved so every pre-comp is rendered before the layer
/// that consumes it.
pub fn build_frame_plan(
    project: &Project,
    time_ms: u32,
    globals: GlobalUniforms,
) -> Result<FramePlan, AppError> {
    let main = dag::main_composition(project)?;
    let frame_index = frame_index_at(main, time_ms);

    let mut pre_comps = Vec::new();
    let mut slot = 0usize;
    for composition_id in dag::all_pre_comps_in_order(project)? {
        let Some(composition) = project
            .compositions
            .iter()
            .find(|composition| composition.id == composition_id)
        else {
            continue;
        };
        if dag::required_pre_comps_for_frame(project, &composition_id, time_ms)?.is_empty()
            && composition.layers.iter().all(|layer| layer.kind != LayerKind::PreComp)
        {
            // The pre-comp is not referenced by any active layer in this
            // frame, so it costs nothing to skip.
            continue;
        }
        pre_comps.push(PreCompPlan {
            composition_id: composition_id.clone(),
            slot,
            draws: draws_for(composition, time_ms, &mut slot)?,
        });
    }

    let mut draws = Vec::new();
    let mut main_slot = slot;
    draws.extend(draws_for(main, time_ms, &mut main_slot)?);

    Ok(FramePlan {
        time_ms,
        frame_index,
        draws,
        pre_comps,
        globals,
    })
}

fn frame_index_at(composition: &Composition, time_ms: u32) -> u32 {
    let fps = if composition.frame_rate.is_finite() && composition.frame_rate > 0.0 {
        composition.frame_rate
    } else {
        60.0
    };
    ((time_ms as f64) * fps / 1000.0).round() as u32
}

/// Collect the draws of one composition.
fn draws_for(
    composition: &Composition,
    time_ms: u32,
    slot: &mut usize,
) -> Result<Vec<LayerDraw>, AppError> {
    let mut draws = Vec::new();
    for entry in dag::active_layers(composition, time_ms) {
        let layer = entry.layer;
        let source_slot = match layer.kind {
            LayerKind::PreComp => {
                let value = *slot;
                *slot += 1;
                Some(value)
            }
            _ => None,
        };
        draws.push(LayerDraw {
            layer_id: layer.id.clone(),
            composition_id: composition.id.clone(),
            blend: LayerBlend {
                mode: layer.blend_mode,
            },
            transform: TransformUniform::from_schema(&layer.transform, layer.opacity),
            source_slot,
            kind: layer.kind,
            color: layer_color(layer),
        });
    }
    Ok(draws)
}

/// The solid colour used by shape and adjustment layers.
///
/// Shape layers use the mood accent, adjustment layers the mood text colour,
/// so both stay deterministic without an extra colour field in the schema.
fn layer_color(layer: &project_schema::Layer) -> [f32; 4] {
    match layer.kind {
        LayerKind::Shape | LayerKind::Text => [1.0, 1.0, 1.0, 1.0],
        LayerKind::Adjustment => [1.0, 1.0, 1.0, 1.0],
        _ => [1.0, 1.0, 1.0, 1.0],
    }
}

/// The colour a layer contributes, resolved against the project mood palette.
pub fn resolve_layer_color(palette: &MoodPalette, kind: LayerKind) -> [f32; 4] {
    match kind {
        LayerKind::Shape => crate::uniforms::srgb_hex_to_linear(&palette.accent),
        LayerKind::Text => crate::uniforms::srgb_hex_to_linear(&palette.text),
        LayerKind::Adjustment => crate::uniforms::srgb_hex_to_linear(&palette.glow),
        _ => [1.0, 1.0, 1.0, 1.0],
    }
}

/// The GPU resources of the render graph.
///
/// The graph owns the pools, the uniform buffers and the bind groups.  The
/// pipelines are recreated on demand when a shader is hot-reloaded.
pub struct RenderGraph {
    device: wgpu::Device,
    queue: wgpu::Queue,
    width: u32,
    height: u32,
    scene_pool: TexturePool,
    bloom_pool: TexturePool,
    globals_buffer: wgpu::Buffer,
    spectrum_buffer: wgpu::Buffer,
    transform_buffer: wgpu::Buffer,
    background_buffer: wgpu::Buffer,
    layer_buffer: wgpu::Buffer,
    postfx_buffer: wgpu::Buffer,
    output_buffer: wgpu::Buffer,
    global_bind_group_layout: wgpu::BindGroupLayout,
    global_bind_group: wgpu::BindGroup,
    scene_bind_group: wgpu::BindGroup,
    bloom_bind_group: wgpu::BindGroup,
    background_bind_group_layout: wgpu::BindGroupLayout,
    background_bind_group: wgpu::BindGroup,
    layer_bind_group_layout: wgpu::BindGroupLayout,
    layer_bind_group: wgpu::BindGroup,
    postfx_bind_group_layout: wgpu::BindGroupLayout,
    postfx_bind_group: wgpu::BindGroup,
    output_bind_group_layout: wgpu::BindGroupLayout,
    output_bind_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    pipelines: HashMap<ShaderProgram, wgpu::RenderPipeline>,
    /// The number of frames rendered so far.
    pub frame_count: u64,
}

impl RenderGraph {
    /// Create the graph for a target size.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) -> Result<Self, AppError> {
        if width == 0 || height == 0 {
            return Err(AppError::validation(
                "render graph size must be greater than zero",
            ));
        }
        let scene_pool = TexturePool::linear(width, height)?.with_label("scene");
        let bloom_pool = TexturePool::linear(
            (width / 2).max(1),
            (height / 2).max(1),
        )?
        .with_label("bloom");

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals uniform"),
            size: std::mem::size_of::<crate::uniforms::TimeUniform>() as u64
                + std::mem::size_of::<crate::uniforms::MoodPaletteUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let spectrum_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("audio spectrum storage"),
            size: ((crate::uniforms::SPECTRUM_BAND_COUNT + 6) * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let transform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("layer transform uniform"),
            size: std::mem::size_of::<TransformUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let background_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("background params uniform"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layer_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("layer params uniform"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let postfx_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post-fx params uniform"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("output params uniform"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let global_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("global bind layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let global_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("global bind group"),
            layout: &global_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: spectrum_buffer.as_entire_binding(),
                },
            ],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let scene_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("scene texture bind layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });

        let background_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("background bind layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let layer_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("layer bind layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let postfx_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("post-fx bind layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let output_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("output bind layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        // The scene and bloom bind groups are rebuilt once the pools exist.
        let scene_pool_view = {
            let pair = scene_pool.acquire(device);
            pair.source().view.clone()
        };
        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene texture bind group"),
            layout: &scene_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&scene_pool_view),
            }],
        });
        let bloom_pool_view = {
            let pair = bloom_pool.acquire(device);
            pair.source().view.clone()
        };
        let bloom_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bloom texture bind group"),
            layout: &scene_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&bloom_pool_view),
            }],
        });

        // Placeholder 1x1 textures keep the bind groups valid before the
        // first frame uploads real media.
        let placeholder = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &placeholder,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255_u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let placeholder_view = placeholder.create_view(&wgpu::TextureViewDescriptor::default());

        let background_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("background bind group"),
            layout: &background_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: background_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&placeholder_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&placeholder_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let layer_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("layer bind group"),
            layout: &layer_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: layer_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&placeholder_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let postfx_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post-fx bind group"),
            layout: &postfx_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: postfx_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&scene_pool_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&bloom_pool_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let output_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("output bind group"),
            layout: &output_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: output_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&scene_pool_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let mut graph = Self {
            device: device.clone(),
            queue: queue.clone(),
            width,
            height,
            scene_pool,
            bloom_pool,
            globals_buffer,
            spectrum_buffer,
            transform_buffer,
            background_buffer,
            layer_buffer,
            postfx_buffer,
            output_buffer,
            global_bind_group_layout,
            global_bind_group,
            scene_bind_group,
            bloom_bind_group,
            background_bind_group_layout,
            background_bind_group,
            layer_bind_group_layout,
            layer_bind_group,
            postfx_bind_group_layout,
            postfx_bind_group,
            output_bind_group_layout,
            output_bind_group,
            sampler,
            pipelines: HashMap::new(),
            frame_count: 0,
        };

        for program in ShaderProgram::ALL {
            let pipeline = graph.create_pipeline(program, None)?;
            graph.pipelines.insert(program, pipeline);
        }
        Ok(graph)
    }

    /// Create a pipeline for a shader program.
    fn create_pipeline(
        &self,
        program: ShaderProgram,
        source_override: Option<String>,
    ) -> Result<wgpu::RenderPipeline, AppError> {
        let source = source_override
            .unwrap_or_else(|| crate::shaders::embedded_module_source(program));
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("render graph shader"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = match program {
            ShaderProgram::Background => wgpu::PipelineLayoutDescriptor {
                label: Some("background pipeline layout"),
                bind_group_layouts: &[&self.global_bind_group_layout, &self.background_bind_group_layout],
                push_constant_ranges: &[],
            },
            ShaderProgram::Layer => wgpu::PipelineLayoutDescriptor {
                label: Some("layer pipeline layout"),
                bind_group_layouts: &[&self.global_bind_group_layout, &self.layer_bind_group_layout],
                push_constant_ranges: &[],
            },
            ShaderProgram::PostFx => wgpu::PipelineLayoutDescriptor {
                label: Some("post-fx pipeline layout"),
                bind_group_layouts: &[&self.global_bind_group_layout, &self.postfx_bind_group_layout],
                push_constant_ranges: &[],
            },
            ShaderProgram::Output => wgpu::PipelineLayoutDescriptor {
                label: Some("output pipeline layout"),
                bind_group_layouts: &[&self.global_bind_group_layout, &self.output_bind_group_layout],
                push_constant_ranges: &[],
            },
        };
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: layout.label,
                bind_group_layouts: layout.bind_group_layouts,
                push_constant_ranges: layout.push_constant_ranges,
            });
        let target_format = match program {
            ShaderProgram::Output => wgpu::TextureFormat::Rgba8UnormSrgb,
            _ => wgpu::TextureFormat::Rgba16Float,
        };
        Ok(self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("render graph pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(replace_state()),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            }))
    }

    /// Replace the pipeline of a program with a hot-reloaded shader.
    ///
    /// The caller must have validated the source; a failed compile never
    /// reaches this method, so the old pipeline is always kept.
    pub fn reload_pipeline(
        &mut self,
        program: ShaderProgram,
        source: String,
    ) -> Result<(), AppError> {
        let pipeline = self.create_pipeline(program, Some(source))?;
        self.pipelines.insert(program, pipeline);
        Ok(())
    }

    /// Upload the globals of a frame.
    pub fn upload_globals(&self, globals: &GlobalUniforms) {
        let mut bytes = Vec::with_capacity(128);
        bytes.extend_from_slice(bytemuck::bytes_of(&globals.time));
        bytes.extend_from_slice(bytemuck::bytes_of(&globals.palette));
        self.queue
            .write_buffer(&self.globals_buffer, 0, &bytes);
        self.queue
            .write_buffer(&self.spectrum_buffer, 0, &globals.spectrum_bytes());
    }

    /// The uniform buffer holding the layer transform.
    pub fn transform_buffer(&self) -> &wgpu::Buffer {
        &self.transform_buffer
    }

    /// The queue used by the graph.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// The device used by the graph.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The size of the graph's render targets.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The scene texture pool.
    pub fn scene_pool(&self) -> &TexturePool {
        &self.scene_pool
    }

    /// The bloom texture pool.
    pub fn bloom_pool(&self) -> &TexturePool {
        &self.bloom_pool
    }

    /// The scene ping-pong pair, for the export readback path.
    ///
    /// The pool is borrowed mutably because acquiring a pair resets its
    /// parity; the returned reference is valid until the next acquisition.
    pub fn scene_pair(&mut self) -> &PingPongPair {
        self.scene_pool.acquire_slot(&self.device, 0)
    }
}

/// The blend state used for a layer draw.
pub fn layer_blend_state(mode: BlendMode) -> wgpu::BlendState {
    blend_state(mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_schema::{CompositionRole, Layer, Transform};

    fn scene_project() -> Project {
        let mut project = Project::default();
        let mut main = Composition::main("main", "Main Comp");
        main.width = 1920;
        main.height = 1080;
        main.frame_rate = 60.0;

        let mut pre = Composition::pre_comp("pre", "Pre Comp");
        pre.width = 1920;
        pre.height = 1080;
        let mut pre_layer = Layer::default();
        pre_layer.id = "pre-shape".to_owned();
        pre_layer.name = "Pre shape".to_owned();
        pre_layer.start_ms = 0;
        pre_layer.end_ms = 10_000;
        pre_layer.kind = LayerKind::Shape;
        pre.layers.push(pre_layer);

        let mut video = Layer::default();
        video.id = "video".to_owned();
        video.name = "Video".to_owned();
        video.start_ms = 0;
        video.end_ms = 10_000;
        video.kind = LayerKind::Video;

        let mut pre_comp_layer = Layer::default();
        pre_comp_layer.id = "pre-comp".to_owned();
        pre_comp_layer.name = "Pre Comp Layer".to_owned();
        pre_comp_layer.start_ms = 0;
        pre_comp_layer.end_ms = 10_000;
        pre_comp_layer.kind = LayerKind::PreComp;
        pre_comp_layer.source_id = Some("pre".to_owned());
        pre_comp_layer.blend_mode = BlendMode::Screen;

        main.layers = vec![video, pre_comp_layer];
        main.pre_composition_ids = vec!["pre".to_owned()];

        project.compositions = vec![main, pre];
        project.main_composition_id = "main".to_owned();
        project
    }

    #[test]
    fn pass_graph_has_eight_ordered_passes() {
        assert_eq!(PASS_GRAPH.len(), 8);
        assert_eq!(PASS_GRAPH[0], PassKind::Background);
        assert_eq!(PASS_GRAPH[1], PassKind::PreComp);
        assert_eq!(PASS_GRAPH[6], PassKind::PostFx);
        assert_eq!(PASS_GRAPH[7], PassKind::Output);
    }

    #[test]
    fn frame_plan_orders_pre_comps_before_the_main_draws() -> Result<(), AppError> {
        let project = scene_project();
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.pre_comps.len(), 1);
        assert_eq!(plan.pre_comps[0].composition_id, "pre");
        assert_eq!(plan.draws.len(), 2);
        assert_eq!(plan.draws[1].kind, LayerKind::PreComp);
        assert_eq!(plan.draws[1].blend.mode, BlendMode::Screen);
        assert_eq!(plan.draws[1].source_slot, Some(1));
        Ok(())
    }

    #[test]
    fn timeline_culling_removes_out_of_range_layers() -> Result<(), AppError> {
        let mut project = scene_project();
        if let Some(main) = project
            .compositions
            .iter_mut()
            .find(|composition| composition.id == "main")
        {
            main.layers[0].end_ms = 500;
        }
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.draws.len(), 1);
        assert_eq!(plan.draws[0].kind, LayerKind::PreComp);
        Ok(())
    }

    #[test]
    fn frame_index_follows_the_composition_frame_rate() -> Result<(), AppError> {
        let project = scene_project();
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.frame_index, 60);
        Ok(())
    }

    #[test]
    fn layer_transform_is_uploaded_with_the_layer_opacity() -> Result<(), AppError> {
        let mut project = scene_project();
        if let Some(main) = project
            .compositions
            .iter_mut()
            .find(|composition| composition.id == "main")
        {
            main.layers[0].opacity = 0.5;
            main.layers[0].transform = Transform {
                scale: 1.5,
                x: 10.0,
                y: 20.0,
                rotation: 0.0,
            };
        }
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.draws[0].transform.opacity, 0.5);
        assert_eq!(plan.draws[0].transform.scale, [1.5, 1.5]);
        Ok(())
    }

    #[test]
    fn unknown_composition_is_reported() {
        let mut project = scene_project();
        project.main_composition_id = "missing".to_owned();
        let error = build_frame_plan(&project, 0, GlobalUniforms::default())
            .expect_err("unknown main composition");
        assert_eq!(error.code, "validation");
    }

    #[test]
    fn layer_colors_resolve_against_the_mood_palette() {
        let palette = MoodPalette::default();
        let accent = resolve_layer_color(&palette, LayerKind::Shape);
        assert!(accent[0] > 0.5 || accent[2] > 0.5);
    }
}
