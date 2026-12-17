use std::collections::HashMap;

use cosmic_text::Align;
use glyphon::{
    Buffer, CacheKey, Color, ContentType, CustomGlyph, FontSystem, LayoutGlyph,
    RasterizedCustomGlyph, Resolution, SwashCache, SwashContent, TextArea, TextAtlas, TextBounds,
    TextRenderer, Viewport,
};
use project_schema::{AppError, LyricDocument, LyricLine, TitleLayout, TitleQuote};

/// Source UVs refer to isolated ink rectangles, including overhangs and combining marks.
pub(super) struct PositionedGlyph {
    pub line: usize,
    pub cluster_byte: usize,
    pub ink: [f32; 4],
    pub cluster: [f32; 4],
    pub atlas_origin: [f32; 2],
}

struct Bitmap {
    left: i32,
    top: i32,
    mask: Vec<u8>,
    glyph: CustomGlyph,
}

#[derive(Default)]
struct Sheet {
    ids: HashMap<CacheKey, Option<usize>>,
    bitmaps: Vec<Bitmap>,
    cursor: [u32; 2],
    row_height: u32,
    used_width: u32,
}

impl Sheet {
    fn bitmap(
        &mut self,
        fonts: &mut FontSystem,
        swash: &mut SwashCache,
        key: CacheKey,
        limit: u32,
        row_width: u32,
    ) -> Result<Option<&Bitmap>, AppError> {
        let id = if let Some(id) = self.ids.get(&key) {
            *id
        } else {
            let image = swash.get_image_uncached(fonts, key);
            let id = if let Some(image) =
                image.filter(|image| image.placement.width > 0 && image.placement.height > 0)
            {
                let p = image.placement;
                if self.cursor[0] + p.width + 2 > row_width {
                    self.cursor[0] = 0;
                    self.cursor[1] += self.row_height;
                    self.row_height = 0;
                }
                if p.width + 2 > limit || self.cursor[1] + p.height + 2 > limit {
                    return Err(AppError::validation(
                        "Visible text exceeds GPU glyph atlas limits",
                    ));
                }
                let id = self.bitmaps.len();
                let glyph = CustomGlyph {
                    id: u16::try_from(id)
                        .map_err(|_| AppError::validation("Too many visible glyphs"))?,
                    left: (self.cursor[0] + 1) as f32,
                    top: (self.cursor[1] + 1) as f32,
                    width: p.width as f32,
                    height: p.height as f32,
                    snap_to_physical_pixel: true,
                    ..Default::default()
                };
                self.cursor[0] += p.width + 2;
                self.row_height = self.row_height.max(p.height + 2);
                self.used_width = self.used_width.max(self.cursor[0]);
                let mask = match image.content {
                    SwashContent::Mask => image.data,
                    SwashContent::Color => image.data.chunks_exact(4).map(|px| px[3]).collect(),
                    SwashContent::SubpixelMask => image
                        .data
                        .chunks_exact(4)
                        .map(|px| *px[..3].iter().max().unwrap_or(&0))
                        .collect(),
                };
                self.bitmaps.push(Bitmap {
                    left: p.left,
                    top: p.top,
                    mask,
                    glyph,
                });
                Some(id)
            } else {
                None
            };
            self.ids.insert(key, id);
            id
        };
        Ok(id.map(|i| &self.bitmaps[i]))
    }
}

fn line_position(layout: Option<TitleLayout>, height: f32, block_height: f32) -> (Align, f32) {
    use TitleLayout::*;
    let alignment = match layout {
        Some(TopLeft | BottomLeft) => Align::Left,
        Some(TopRight | BottomRight) => Align::Right,
        _ => Align::Center,
    };
    let top = match layout {
        None => height * 0.85 - block_height,
        Some(Center) => (height - block_height) * 0.5,
        Some(TopLeft | TopCenter | TopRight) => height * 0.08,
        _ => height * 0.9 - block_height,
    };
    (alignment, top)
}

fn cluster_bounds(glyphs: &[LayoutGlyph]) -> HashMap<usize, (f32, f32)> {
    let mut result = HashMap::new();
    for glyph in glyphs {
        let right = glyph.x + glyph.w;
        let bounds = result.entry(glyph.start).or_insert((glyph.x, right));
        bounds.0 = bounds.0.min(glyph.x);
        bounds.1 = bounds.1.max(right);
    }
    result
}

pub(super) struct CoverageBuilder {
    cache: glyphon::Cache,
    viewport: Viewport,
    swash: SwashCache,
}
impl CoverageBuilder {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let cache = glyphon::Cache::new(device);
        Self {
            viewport: Viewport::new(device, &cache),
            cache,
            swash: SwashCache::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        fonts: &mut FontSystem,
        lines: &[LyricLine],
        titles: &[TitleQuote],
        doc: &LyricDocument,
        layout: Option<TitleLayout>,
        width: u32,
        height: u32,
    ) -> Result<Option<(wgpu::TextureView, Vec<PositionedGlyph>)>, AppError> {
        let mut sheet = Sheet::default();
        let mut instances = Vec::new();
        let mut stack_height = 0.;
        let left = width as f32 * 0.05;
        let limit = device.limits().max_texture_dimension_2d;
        let attrs = crate::fonts::text_attrs(fonts.db(), &doc.text_material);
        // Timed cues and static title boxes share one glyph mask and draw.
        for index in 0..lines.len() + titles.len() {
            let (buffer, left, top) = if let Some(line) = lines.get(index) {
                let mut material = doc.text_material.clone();
                material.font_size_px *= width.min(height) as f32 / 1080.;
                let mut buffer = Buffer::new(
                    fonts,
                    glyphon::Metrics::new(material.font_size_px, material.font_size_px * 1.5),
                );
                buffer.set_size(fonts, Some(width as f32 * 0.9), Some(height as f32));
                buffer.set_text(fonts, &line.text, attrs, glyphon::Shaping::Advanced);
                let (alignment, _) = line_position(layout, height as f32, 0.);
                for paragraph in &mut buffer.lines {
                    paragraph.set_align(Some(alignment));
                }
                buffer.shape_until_scroll(fonts, false);
                let h = buffer
                    .layout_runs()
                    .map(|r| r.line_top + r.line_height)
                    .fold(0., f32::max);
                let (_, top) = line_position(layout, height as f32, h);
                let top = (top - stack_height).max(0.);
                stack_height += h + 12.;
                (buffer, left, top)
            } else {
                crate::title::shape(fonts, &titles[index - lines.len()], width, height)
            };
            let mut offset = 0;
            let starts: Vec<_> = buffer
                .lines
                .iter()
                .map(|l| {
                    let start = offset;
                    offset += l.text().len() + l.ending().as_str().len();
                    start
                })
                .collect();
            for run in buffer.layout_runs() {
                let bounds = cluster_bounds(run.glyphs);
                for glyph in run.glyphs {
                    let physical = glyph.physical((left, top), 1.);
                    let Some(bitmap) = sheet.bitmap(
                        fonts,
                        &mut self.swash,
                        physical.cache_key,
                        limit,
                        width.clamp(512, limit),
                    )?
                    else {
                        continue;
                    };
                    let (x, right) = bounds[&glyph.start];
                    instances.push(PositionedGlyph {
                        line: index,
                        cluster_byte: starts[run.line_i] + glyph.start,
                        ink: [
                            (physical.x + bitmap.left) as f32,
                            (physical.y + run.line_y.round() as i32 - bitmap.top) as f32,
                            bitmap.glyph.width,
                            bitmap.glyph.height,
                        ],
                        cluster: [
                            left + x,
                            top + run.line_top,
                            (right - x).max(1.),
                            run.line_height,
                        ],
                        atlas_origin: [bitmap.glyph.left, bitmap.glyph.top],
                    });
                }
            }
        }
        if instances.is_empty() {
            return Ok(None);
        }
        let resolution = Resolution {
            width: sheet.used_width,
            height: sheet.cursor[1] + sheet.row_height,
        };
        let mask = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("isolated glyph coverage"),
                size: wgpu::Extent3d {
                    width: resolution.width,
                    height: resolution.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        // IDs are local to this sheet. A new atlas prevents stale IDs from resolving to a previous cue.
        let mut atlas = TextAtlas::new(device, queue, &self.cache, wgpu::TextureFormat::Rgba8Unorm);
        let mut renderer = TextRenderer::new(&mut atlas, device, Default::default(), None);
        let empty = Buffer::new_empty(glyphon::Metrics::new(16., 24.));
        let custom: Vec<_> = sheet.bitmaps.iter().map(|b| b.glyph).collect();
        self.viewport.update(queue, resolution);
        renderer
            .prepare_with_custom(
                device,
                queue,
                fonts,
                &mut atlas,
                &self.viewport,
                [TextArea {
                    buffer: &empty,
                    left: 0.,
                    top: 0.,
                    scale: 1.,
                    bounds: TextBounds::default(),
                    default_color: Color::rgb(255, 255, 255),
                    custom_glyphs: &custom,
                }],
                &mut self.swash,
                |r| {
                    sheet
                        .bitmaps
                        .get(usize::from(r.id))
                        .map(|b| RasterizedCustomGlyph {
                            data: b.mask.clone(),
                            content_type: ContentType::Mask,
                        })
                },
            )
            .map_err(|e| AppError::new("text_prepare", e.to_string()))?;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glyphon isolated ink"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &mask,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        renderer
            .render(&atlas, &self.viewport, &mut pass)
            .map_err(|e| AppError::new("text_render", e.to_string()))?;
        drop(pass);
        Ok(Some((mask, instances)))
    }
}
