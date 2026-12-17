use project_schema::{LyricFormat, TextMaterial};
use text_karaoke::{
    fonts::shape,
    gpu::instance,
    parser::{parse, serialize},
    FontSystem,
};
#[test]
fn enhanced_vietnamese_roundtrip() -> Result<(), project_schema::AppError> {
    let doc=parse("[00:01.000]<00:01.000>những <00:01.500>ánh sáng lấp lánh<00:03.000>\n[00:04.000]<00:04.000>người dệt<00:05.000>",LyricFormat::EnhancedLrc)?;
    assert_eq!(doc.lines[0].text, "những ánh sáng lấp lánh");
    assert_eq!(doc.lines[0].words[0].end_ms, 1500);
    let again = parse(
        &serialize(&doc, LyricFormat::EnhancedLrc)?,
        LyricFormat::EnhancedLrc,
    )?;
    assert_eq!(doc.lines, again.lines);
    let srt = parse(&serialize(&doc, LyricFormat::Srt)?, LyricFormat::Srt)?;
    assert_eq!(srt.lines[0].end_ms, 3000);
    assert_eq!(srt.lines[1].text, "người dệt");
    Ok(())
}
#[test]
fn offsets_repeats_and_errors() {
    let doc = parse(
        "[offset:250]\n[00:01.00][00:03.00]người dệt",
        LyricFormat::EnhancedLrc,
    )
    .unwrap();
    assert_eq!(doc.lines[0].start_ms, 1250);
    assert_eq!(doc.lines[0].end_ms, 3250);
    for s in [
        "[00:61]bad",
        "[00:01]<00:02>x<00:01>",
        "[offset:-2000]\n[00:01]bad",
        "[99999999999999999:00]bad",
        "[00:01]oops<",
    ] {
        assert!(parse(s, LyricFormat::EnhancedLrc).is_err(), "{s}");
    }
    assert!(parse("1\n00:00:02,000 --> 00:00:01,000\nbad", LyricFormat::Srt).is_err());
    let d = parse(
        "1\r\n00:00:01,250 --> 00:00:02,500\r\nngười\r\ndệt\r\n",
        LyricFormat::Srt,
    )
    .unwrap();
    assert_eq!(d.lines[0].text, "người\ndệt");
}
#[test]
fn deterministic_frame_boundaries_and_cluster_index() {
    let d = parse(
        "[00:01.000]<00:01.000>những <00:02.000>ánh<00:03.000>",
        LyricFormat::EnhancedLrc,
    )
    .unwrap();
    let l = &d.lines[0];
    let a = instance(l, &d, "những ".len(), 120.0 / 60.0 * 1000., 0.5);
    let b = instance(l, &d, "những ".len(), 2000., 0.5);
    assert_eq!(bytemuck::bytes_of(&a), bytemuck::bytes_of(&b));
    assert_eq!(a.char_index, 6);
    assert_eq!(a.karaoke_fill, 0.);
    assert_eq!(instance(l, &d, 0, 1500., 0.).karaoke_fill, 1.);
    assert_eq!(std::mem::size_of_val(&a), 80);
}
#[test]
fn vietnamese_shaping_at_4k_preserves_clusters() {
    let mut fonts = FontSystem::new();
    let material = TextMaterial {
        font_size_px: 128.,
        ..Default::default()
    };
    for text in [
        "những ánh sáng lấp lánh",
        "người dệt",
        "ngu\u{031b}o\u{031b}\u{0300}i de\u{0323}\u{0302}t",
    ] {
        let buffer = shape(&mut fonts, text, &material, 3840., 2160.);
        let mut count = 0;
        for run in buffer.layout_runs() {
            assert!(run.line_w > 0. && run.line_w < 3840.);
            for g in run.glyphs {
                count += 1;
                assert_ne!(g.glyph_id, 0, "missing Vietnamese glyph");
                assert!(text.is_char_boundary(g.start) && text.is_char_boundary(g.end));
                assert!(g.x.is_finite() && g.y.is_finite());
            }
        }
        assert!(count > 0);
    }
}

#[test]
fn legacy_words_gaps_and_multiline_conversion() -> Result<(), project_schema::AppError> {
    let p = project_schema::Project::from_json(include_str!(
        "../../project-schema/tests/fixtures/full-project.mvproj"
    ))?;
    let encoded = serialize(&p.lyric_document, LyricFormat::EnhancedLrc)?;
    let roundtrip = parse(&encoded, LyricFormat::EnhancedLrc)?;
    assert_eq!(roundtrip.lines[0].text, p.lyric_document.lines[0].text);
    let original = parse(
        "[00:01.000]<00:01.000>người <00:01.500><00:02.000>dệt<00:03.000>",
        LyricFormat::EnhancedLrc,
    )?;
    let copy = parse(
        &serialize(&original, LyricFormat::EnhancedLrc)?,
        LyricFormat::EnhancedLrc,
    )?;
    assert_eq!(copy.lines, original.lines);
    assert_eq!(copy.lines[0].words[0].end_ms, 1500);
    let multiline = parse(
        "1\n00:00:01,000 --> 00:00:03,000\nngười\ndệt",
        LyricFormat::Srt,
    )?;
    let flat = parse(
        &serialize(&multiline, LyricFormat::EnhancedLrc)?,
        LyricFormat::EnhancedLrc,
    )?;
    assert_eq!(flat.lines[0].text, "người dệt");
    Ok(())
}

#[test]
fn classic_lrc_exports_only_line_starts_and_enhanced_preserves_silent_tail(
) -> Result<(), project_schema::AppError> {
    let doc = parse(
        "[00:01.000]người <00:02.000>dệt<00:02.400><00:03.000>\n[00:04.000]những ánh sáng lấp lánh",
        LyricFormat::Lrc,
    )?;
    assert_eq!(doc.lines[0].words[1].end_ms, 2400);
    assert_eq!(doc.lines[0].end_ms, 3000);
    let enhanced = serialize(&doc, LyricFormat::EnhancedLrc)?;
    assert_eq!(
        parse(&enhanced, LyricFormat::EnhancedLrc)?.lines[0],
        doc.lines[0]
    );
    let classic = serialize(&doc, LyricFormat::Lrc)?;
    assert_eq!(
        classic,
        "[00:01.000]người dệt\n[00:04.000]những ánh sáng lấp lánh\n"
    );
    let plain = parse(&classic, LyricFormat::Lrc)?;
    assert!(plain.lines[0].words.is_empty());
    assert_eq!(plain.lines[0].end_ms, 4000);
    Ok(())
}

#[test]
fn whitespace_only_srt_separators_preserve_overlapping_cues() -> Result<(), project_schema::AppError>
{
    let doc = parse("\u{feff}\n1\r\n00:00:01,000 --> 00:00:03,000\r\nngười dệt\r\n  \r\n\r\n2\r\n00:00:02,500 --> 00:00:04,000\r\nlấp lánh\r\n",LyricFormat::Srt)?;
    assert_eq!(doc.lines.len(), 2);
    assert_eq!(doc.lines[0].text, "người dệt");
    assert_eq!(doc.lines[1].start_ms, 2500);
    assert_eq!(
        parse(&serialize(&doc, LyricFormat::Srt)?, LyricFormat::Srt)?.lines,
        doc.lines
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_font_selection_shapes_vietnamese_in_the_selected_family() {
    let mut fonts = FontSystem::new();
    // These ship as regular/bold, not the 600 requested by a default project.
    for family in ["Times New Roman", "Arial"] {
        let material = TextMaterial {
            font_family: family.into(),
            ..TextMaterial::default()
        };
        let buffer = shape(&mut fonts, "Tiếng Việt Đường về", &material, 1920., 1080.);
        let glyphs: Vec<_> = buffer.layout_runs().flat_map(|run| run.glyphs).collect();
        assert!(!glyphs.is_empty());
        for glyph in glyphs {
            let face = fonts.db().face(glyph.font_id).expect("rendered face");
            assert_ne!(glyph.glyph_id, 0);
            assert!(
                face.families.iter().any(|(name, _)| name == family),
                "expected {family}, got {}",
                face.post_script_name
            );
        }
    }
}

#[cfg(windows)]
#[test]
fn imported_windows_font_uses_its_own_metadata() -> Result<(), project_schema::AppError> {
    let dir = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("Fonts");
    let path = dir.join("times.ttf");
    if path.is_file() {
        let entries = text_karaoke::fonts::font_file_families(&path)?;
        assert!(entries
            .iter()
            .any(|f| f.family == "Times New Roman" && f.category == "Serif"));
        assert!(entries.iter().all(|f| f.category == "Serif"));
    }
    assert!(text_karaoke::fonts::font_file_families(&dir.join("missing.otf")).is_err());
    let fonts = text_karaoke::fonts::list_fonts(&["missing.otf".into()])?;
    assert!(fonts.iter().any(|font| font.family == "Segoe UI"));
    Ok(())
}
