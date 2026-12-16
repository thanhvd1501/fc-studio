use project_schema::{AppError, FontEntry, LyricDocument, LyricFormat};
#[tauri::command]
#[specta::specta]
pub async fn text_fonts(font_files: Vec<String>) -> Result<Vec<FontEntry>, AppError> {
    tauri::async_runtime::spawn_blocking(move || text_karaoke::fonts::list_fonts(&font_files))
        .await
        .map_err(|e| AppError::new("font", e.to_string()))?
}
#[tauri::command]
#[specta::specta]
pub async fn text_import_font(path: String) -> Result<Vec<FontEntry>, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        text_karaoke::fonts::font_file_families(std::path::Path::new(&path))
    })
    .await
    .map_err(|e| AppError::new("font", e.to_string()))?
}
#[tauri::command]
#[specta::specta]
pub fn text_parse(source: String, format: LyricFormat) -> Result<LyricDocument, AppError> {
    text_karaoke::parser::parse(&source, format)
}
#[tauri::command]
#[specta::specta]
pub fn text_serialize(document: LyricDocument, format: LyricFormat) -> Result<String, AppError> {
    text_karaoke::parser::serialize(&document, format)
}
