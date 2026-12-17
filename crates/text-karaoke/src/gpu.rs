use crate::coverage::CoverageBuilder;
use glyphon::FontSystem;
use project_schema::{AppError, LyricAnimation, LyricDocument, LyricLine, TitleQuote};

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlyphInstance {
    pub rect: [f32; 4],
    pub char_index: u32,
    pub in_progress: f32,
    pub out_progress: f32,
    pub loop_phase: f32,
    pub karaoke_fill: f32,
    pub beat_energy: f32,
    pub preset: u32,
    pub flags: u32,
    pub color: [f32; 4],
    pub effects: [f32; 4],
}
fn progress(t: f64, start: u32, duration: u32) -> f32 {
    ((t - f64::from(start)) / f64::from(duration.max(1))).clamp(0., 1.) as f32
}
fn tint(color: &str) -> [f32; 4] {
    let rgb = u32::from_str_radix(color.trim_start_matches('#'), 16).unwrap_or(0xffffff);
    [
        ((rgb >> 16) & 255) as f32 / 255.,
        ((rgb >> 8) & 255) as f32 / 255.,
        (rgb & 255) as f32 / 255.,
        1.,
    ]
}
pub fn instance(
    line: &LyricLine,
    doc: &LyricDocument,
    byte: usize,
    t: f64,
    beat: f32,
) -> GlyphInstance {
    let s = &doc.settings;
    let ranges = line.word_ranges().unwrap_or_default();
    let word = line
        .words
        .iter()
        .zip(ranges)
        .find(|(_, (start, end))| byte >= *start && byte < *end);
    let fill = if !s.karaoke {
        0.
    } else if let Some((w, (start, _))) = word {
        (progress(t, w.start_ms, w.end_ms - w.start_ms) * w.text.chars().count() as f32
            - line.text.get(start..byte).map_or(0, |v| v.chars().count()) as f32)
            .clamp(0., 1.)
    } else if line.words.is_empty() {
        (progress(t, line.start_ms, line.end_ms - line.start_ms) * line.text.chars().count() as f32
            - line.text.get(..byte).map_or(0, |v| v.chars().count()) as f32)
            .clamp(0., 1.)
    } else {
        0.
    };
    let phase =
        ((t - f64::from(line.start_ms)) / f64::from(s.loop_ms.max(1))).rem_euclid(1.) as f32;
    let anim = |a: LyricAnimation| a as u32;
    GlyphInstance {
        rect: [0.; 4],
        char_index: line
            .text
            .get(..byte)
            .map_or(0, |v| v.chars().count() as u32),
        in_progress: if s.in_ms == 0 {
            1.
        } else {
            progress(t, line.start_ms, s.in_ms)
        },
        out_progress: if s.out_ms == 0 {
            0.
        } else {
            progress(t, line.end_ms.saturating_sub(s.out_ms), s.out_ms)
        },
        loop_phase: phase,
        karaoke_fill: fill,
        beat_energy: if beat.is_finite() {
            beat.clamp(0., 1.)
        } else {
            0.
        },
        preset: s.preset,
        flags: anim(doc.animation.in_animation)
            | (anim(doc.animation.out_animation) << 4)
            | (anim(doc.animation.loop_animation) << 8)
            | ((s.beat_sync as u32) << 12),
        color: tint(&doc.text_material.color),
        effects: [
            doc.text_material.glow_intensity,
            doc.text_material.extrusion_depth,
            0.,
            0.,
        ],
    }
}

/// The 80-byte animation/material record is followed by independent ink and cluster coordinates.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuGlyph {
    material: GlyphInstance,
    uv_screen: [f32; 4],
    cluster: [f32; 4],
}

struct Timing {
    line: [u32; 2],
    fill: [u32; 2],
    units: f32,
    unit_index: f32,
}

struct Layout {
    document: LyricDocument,
    titles: Vec<TitleQuote>,
    /// One block index per static glyph, after the timed glyphs in `instances`.
    title_indices: Vec<usize>,
    title: String,
    placement: project_schema::TitleLayout,
    size: (u32, u32),
    gpu: Option<(wgpu::BindGroup, wgpu::Buffer)>,
    instances: Vec<GpuGlyph>,
    timings: Vec<Timing>,
}
pub struct TextPass {
    fonts: FontSystem,
    coverage: CoverageBuilder,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    loaded: Vec<String>,
    cached: Option<Layout>,
}
impl TextPass {
    pub fn new(device: &wgpu::Device, _queue: &wgpu::Queue) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glyph material inputs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("4K LUX text"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/text_lux.wgsl").into(),
            ),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("per glyph LUX"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        Self {
            fonts: FontSystem::new(),
            coverage: CoverageBuilder::new(device),
            layout,
            pipeline,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            loaded: vec![],
            cached: None,
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        doc: &LyricDocument,
        titles: &[TitleQuote],
        title: &str,
        title_layout: project_schema::TitleLayout,
        t: f64,
        beat: f32,
        width: u32,
        height: u32,
    ) -> Result<Option<(wgpu::BindGroup, u32)>, AppError> {
        if doc.lines.is_empty() && title.is_empty() && titles.is_empty() {
            return Ok(None);
        }
        if doc.settings.font_files != self.loaded {
            let mut fonts = FontSystem::new();
            crate::fonts::load_project_fonts(fonts.db_mut(), &doc.settings.font_files);
            self.fonts = fonts;
            // Font IDs are local to a database. Don't reuse bitmaps for old IDs.
            self.coverage = CoverageBuilder::new(device);
            self.loaded.clone_from(&doc.settings.font_files);
            self.cached = None;
        }
        let same = self.cached.as_ref().is_some_and(|c| {
            c.size == (width, height)
                && c.title == title
                && c.placement == title_layout
                && c.titles.len() == titles.len()
                && c.titles
                    .iter()
                    .zip(titles)
                    .all(|(a, b)| crate::title::same_shape(a, b))
                && c.document == *doc
        });
        if !same {
            doc.validate()?;
            let is_title = doc.lines.is_empty() && !title.is_empty();
            let fallback;
            let lines = if is_title {
                fallback = [LyricLine {
                    id: "title".into(),
                    start_ms: 0,
                    end_ms: u32::MAX,
                    text: title.into(),
                    words: Vec::new(),
                }];
                &fallback[..]
            } else {
                doc.lines.as_slice()
            };
            let coverage = self.coverage.build(
                device,
                queue,
                encoder,
                &mut self.fonts,
                lines,
                titles,
                doc,
                is_title.then_some(title_layout),
                width,
                height,
            )?;
            let mut cached = Layout {
                document: doc.clone(),
                titles: titles.to_vec(),
                title_indices: Vec::new(),
                title: title.to_owned(),
                placement: title_layout,
                size: (width, height),
                gpu: None,
                instances: Vec::new(),
                timings: Vec::new(),
            };
            if let Some((mask, glyphs)) = coverage {
                let ranges = lines
                    .iter()
                    .map(|l| l.word_ranges())
                    .collect::<Result<Vec<_>, _>>()?;
                // Rank by shaped cluster, not scalar count: NFD diacritics and base glyphs
                // advance together, and ligatures own their full advance.
                let mut starts: Vec<Vec<usize>> = vec![Vec::new(); lines.len()];
                let (timed, labels) =
                    glyphs.split_at(glyphs.partition_point(|g| g.line < lines.len()));
                for glyph in timed {
                    starts[glyph.line].push(glyph.cluster_byte);
                }
                for line in &mut starts {
                    line.sort_unstable();
                    line.dedup();
                }
                for glyph in timed {
                    let line = &lines[glyph.line];
                    let byte = glyph.cluster_byte;
                    let ranks = &starts[glyph.line];
                    let rank = ranks.partition_point(|start| *start < byte);
                    let mut timing = Timing {
                        line: [line.start_ms, line.end_ms],
                        fill: [line.start_ms, line.end_ms],
                        units: ranks.len() as f32,
                        unit_index: rank as f32,
                    };
                    let words = &ranges[glyph.line];
                    if let Some((i, (start, end))) = words
                        .iter()
                        .enumerate()
                        .find(|(_, (s, e))| byte >= *s && byte < *e)
                    {
                        let w = &line.words[i];
                        timing.fill = [w.start_ms, w.end_ms];
                        let first = ranks.partition_point(|s| s < start);
                        timing.units = (ranks.partition_point(|s| s < end) - first) as f32;
                        timing.unit_index = (rank - first) as f32;
                    } else if !line.words.is_empty() || is_title {
                        timing.units = 0.;
                    }
                    let mut material = instance(line, doc, byte, t, beat);
                    material.rect = glyph.ink;
                    material.effects[2] = rank as f32;
                    material.effects[3] = rank as f32 / ranks.len().max(1) as f32;
                    cached.timings.push(timing);
                    cached.instances.push(GpuGlyph {
                        material,
                        uv_screen: [
                            glyph.atlas_origin[0],
                            glyph.atlas_origin[1],
                            width as f32,
                            height as f32,
                        ],
                        cluster: glyph.cluster,
                    });
                }
                // All shadows go under all letters, so adjacent glyphs and
                // combining marks cannot shade each other. Static labels don't
                // inherit karaoke fill, cue fades, beat animation or presets.
                for shadow in [true, false] {
                    for glyph in labels {
                        let index = glyph.line - lines.len();
                        let style = &titles[index].style;
                        let [x, y] = crate::title::origin(style, width, height);
                        let mut rect = glyph.ink;
                        let mut cluster = glyph.cluster;
                        rect[0] += x;
                        rect[1] += y;
                        cluster[0] += x;
                        cluster[1] += y;
                        let color = if shadow {
                            rect[1] += (height.min(width) as f32 / 540.).round().max(1.);
                            [0.01, 0.02, 0.06, 0.68]
                        } else {
                            tint(&style.color)
                        };
                        cached.title_indices.push(index);
                        cached.instances.push(GpuGlyph {
                            material: GlyphInstance {
                                rect,
                                color,
                                ..bytemuck::Zeroable::zeroed()
                            },
                            uv_screen: [
                                glyph.atlas_origin[0],
                                glyph.atlas_origin[1],
                                width as f32,
                                height as f32,
                            ],
                            cluster,
                        });
                    }
                }
                let bytes = std::mem::size_of_val(cached.instances.as_slice()) as u64;
                if bytes > u64::from(device.limits().max_storage_buffer_binding_size) {
                    return Err(AppError::validation(
                        "Visible text exceeds GPU instance limit",
                    ));
                }
                let storage = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("animated glyphs"),
                    size: bytes,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("text coverage and animation"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&mask),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: storage.as_entire_binding(),
                        },
                    ],
                });
                cached.gpu = Some((group, storage));
            }
            self.cached = Some(cached);
        }
        let cache = self
            .cached
            .as_mut()
            .ok_or_else(|| AppError::validation("Missing text layout"))?;
        let Some((group, storage)) = &cache.gpu else {
            return Ok(None);
        };
        // A drag only changes integer translations. The expensive text
        // shaping, rasterization and atlas allocation stay cached.
        let moved = cache.titles != titles;
        let (animated, labels) = cache.instances.split_at_mut(cache.timings.len());
        if moved {
            for (glyph, &index) in labels.iter_mut().zip(&cache.title_indices) {
                let old = crate::title::origin(&cache.titles[index].style, width, height);
                let new = crate::title::origin(&titles[index].style, width, height);
                for axis in 0..2 {
                    glyph.material.rect[axis] += new[axis] - old[axis];
                    glyph.cluster[axis] += new[axis] - old[axis];
                }
            }
            cache.titles.clone_from_slice(titles);
        }
        for (glyph, timing) in animated.iter_mut().zip(&cache.timings) {
            let m = &mut glyph.material;
            let start = timing.line[0];
            let end = timing.line[1];
            let duration = end.saturating_sub(start);
            let settings = &doc.settings;
            let enter = duration.min(settings.in_ms);
            let leave = duration.min(settings.out_ms);
            m.in_progress = if enter == 0 {
                1.
            } else {
                progress(t, start, enter)
            };
            m.out_progress = if leave == 0 {
                0.
            } else {
                progress(t, end - leave, leave)
            };
            m.loop_phase =
                ((t - f64::from(start)) / f64::from(settings.loop_ms.max(1))).rem_euclid(1.) as f32;
            m.beat_energy = if beat.is_finite() {
                beat.clamp(0., 1.)
            } else {
                0.
            };
            m.karaoke_fill = if settings.karaoke {
                (progress(t, timing.fill[0], timing.fill[1] - timing.fill[0]) * timing.units
                    - timing.unit_index)
                    .clamp(0., 1.)
            } else {
                0.
            };
        }
        if !same || moved {
            queue.write_buffer(storage, 0, bytemuck::cast_slice(&cache.instances));
        } else if !animated.is_empty() {
            queue.write_buffer(storage, 0, bytemuck::cast_slice(animated));
        }
        Ok(Some((group.clone(), cache.instances.len() as u32)))
    }
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        group: &wgpu::BindGroup,
        count: u32,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("HDR text materials"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..6, 0..count);
    }
}
