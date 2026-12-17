use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight};
use project_schema::{AppError, FontEntry, TextMaterial};
use std::path::Path;
use std::{collections::BTreeMap, sync::Arc};

/// Prefer OpenType OS/2 classification (sFamilyClass and PANOSE) over name hints.
fn category(data: &[u8], index: u32) -> Option<&'static str> {
    let face = ttf_parser::RawFace::parse(data, index).ok()?;
    let os2 = face.table(ttf_parser::Tag::from_bytes(b"OS/2"))?;
    match os2.get(30)? {
        // high byte of sFamilyClass
        1..=5 | 7 => return Some("Serif"),
        8 => return Some("Sans"),
        9 | 12 => return Some("Display"),
        10 => return Some("Script"),
        _ => (),
    }
    match (os2.get(32)?, os2.get(33)?) {
        (2, 2..=10) => Some("Serif"),
        (2, 11..=15) => Some("Sans"),
        (3, _) => Some("Script"),
        (4..=5, _) => Some("Display"),
        _ => None,
    }
}
fn families(db: &fontdb::Database) -> Vec<FontEntry> {
    let mut found = BTreeMap::new();
    for face in db.faces() {
        for (family, _) in &face.families {
            found.entry(family.clone()).or_insert_with(|| {
                if face.monospaced {
                    return "Mono";
                }
                db.with_face_data(face.id, category)
                    .flatten()
                    .unwrap_or_else(|| {
                        let name = family.to_lowercase();
                        if name.contains("script") || name.contains("hand") {
                            "Script"
                        } else if name.contains("display") || name.contains("stencil") {
                            "Display"
                        } else if name.contains("serif") && !name.contains("sans") {
                            "Serif"
                        } else {
                            "Sans"
                        }
                    })
            });
        }
    }
    found
        .into_iter()
        .map(|(family, category)| FontEntry {
            family,
            category: category.into(),
        })
        .collect()
}
fn load_file(db: &mut fontdb::Database, path: &Path) -> Result<(), AppError> {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
    {
        return Err(AppError::validation("Select a .ttf or .otf font"));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| AppError::new("font", format!("{}: {e}", path.display())))?;
    if db
        .load_font_source(fontdb::Source::Binary(Arc::new(bytes)))
        .is_empty()
    {
        return Err(AppError::validation("Invalid font file"));
    }
    Ok(())
}
/// Keep working fonts usable when a project references a moved or invalid file.
/// Explicit imports still validate strictly via font_file_families.
pub(crate) fn load_project_fonts(db: &mut fontdb::Database, files: &[String]) {
    for file in files {
        let _ = load_file(db, Path::new(file));
    }
}
pub fn list_fonts(files: &[String]) -> Result<Vec<FontEntry>, AppError> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    load_project_fonts(&mut db, files);
    Ok(families(&db))
}
pub fn font_file_families(path: &Path) -> Result<Vec<FontEntry>, AppError> {
    let mut db = fontdb::Database::new();
    load_file(&mut db, path)?;
    Ok(families(&db))
}
pub fn import_font(system: &mut FontSystem, path: &Path) -> Result<(), AppError> {
    load_file(system.db_mut(), path)
}

/// cosmic-text 0.12 checks the requested family only at an exact weight, style
/// and stretch. Resolve those from the closest real face before shaping, or a
/// request for semibold (600) can silently turn every family into Segoe UI.
pub(crate) fn text_attrs<'a>(db: &fontdb::Database, material: &'a TextMaterial) -> Attrs<'a> {
    let weight = Weight(material.weight);
    for name in [
        material.font_family.as_str(),
        "Segoe UI",
        "Arial",
        "DejaVu Sans",
    ] {
        let family = Family::Name(name);
        let query = fontdb::Query {
            families: &[family],
            weight,
            ..Default::default()
        };
        if let Some(face) = db.query(&query).and_then(|id| db.face(id)) {
            return Attrs::new()
                .family(family)
                .weight(face.weight)
                .style(face.style)
                .stretch(face.stretch);
        }
    }
    Attrs::new().weight(weight)
}

pub fn shape(
    system: &mut FontSystem,
    text: &str,
    material: &TextMaterial,
    width: f32,
    height: f32,
) -> Buffer {
    let size = material.font_size_px.clamp(8., 512.);
    let mut buffer = Buffer::new(system, Metrics::new(size, size * 1.5));
    buffer.set_size(system, Some(width), Some(height));
    let attrs = text_attrs(system.db(), material);
    buffer.set_text(system, text, attrs, Shaping::Advanced);
    buffer.shape_until_scroll(system, false);
    buffer
}
