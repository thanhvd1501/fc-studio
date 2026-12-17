use cosmic_text::{Align, Buffer, FontSystem, Metrics, Shaping, Wrap};
use project_schema::{TextMaterial, TitleAlign, TitleQuote, TitleStyle};

/// Positions are percentages of the frame, not the composition's design pixels.
/// Snap the translation only; layout remains subpixel and reusable during drags.
pub(super) fn origin(style: &TitleStyle, width: u32, height: u32) -> [f32; 2] {
    let axis = |center: f32, extent: f32, pixels: u32| {
        ((center - extent * 0.5).clamp(0., (100. - extent).max(0.)) * pixels as f32 / 100.).round()
    };
    [
        axis(style.x, style.width, width),
        axis(style.y, style.height, height),
    ]
}

pub(super) fn same_shape(old: &TitleQuote, new: &TitleQuote) -> bool {
    let a = &old.style;
    let b = &new.style;
    old.text == new.text
        && a.width == b.width
        && a.height == b.height
        && a.font_size_px == b.font_size_px
        && a.font_family == b.font_family
        && a.weight == b.weight
        && a.color == b.color
        && a.align == b.align
}

/// Shape in box-local coordinates. Measure without a height limit: clipping the
/// buffer early would make the last line(s) disappear instead of triggering fit.
pub(super) fn shape(
    fonts: &mut FontSystem,
    block: &TitleQuote,
    width: u32,
    height: u32,
) -> (Buffer, f32, f32) {
    let style = &block.style;
    let w = width as f32 * style.width / 100.;
    let h = height as f32 * style.height / 100.;
    let material = TextMaterial {
        font_family: style.font_family.clone(),
        weight: style.weight,
        ..Default::default()
    };
    let align = match style.align {
        TitleAlign::Left => Align::Left,
        TitleAlign::Center => Align::Center,
        TitleAlign::Right => Align::Right,
    };
    let metrics = |px: f32| Metrics::new(px, px * 1.25);
    let max_px = (style.font_size_px * width.min(height) as f32 / 1080.).min(h / 1.25);
    let mut buffer = Buffer::new(fonts, metrics(max_px));
    buffer.set_size(fonts, Some(w), None);
    buffer.set_wrap(fonts, Wrap::WordOrGlyph);
    let attrs = crate::fonts::text_attrs(fonts.db(), &material);
    buffer.set_text(fonts, &block.text, attrs, Shaping::Advanced);
    for paragraph in &mut buffer.lines {
        paragraph.set_align(Some(align));
    }
    buffer.shape_until_scroll(fonts, false);
    let fits = |buffer: &Buffer| {
        buffer
            .layout_runs()
            .all(|r| r.line_w <= w + 0.01 && r.line_top + r.line_height <= h + 0.01)
    };
    if !fits(&buffer) {
        let (mut lo, mut hi) = (0., max_px);
        for _ in 0..12 {
            let mid = (lo + hi) * 0.5;
            buffer.set_metrics(fonts, metrics(mid));
            if fits(&buffer) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        buffer.set_metrics(fonts, metrics(lo.max(max_px / 4096.)));
    }
    let extent = buffer
        .layout_runs()
        .last()
        .map_or(0., |r| r.line_top + r.line_height);
    (buffer, 0., ((h - extent) * 0.5).max(0.))
}
