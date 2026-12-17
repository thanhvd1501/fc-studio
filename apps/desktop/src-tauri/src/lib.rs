mod editor;
mod dj_remix;
mod inspector;
mod text;
mod exports;
mod file_picker;
mod renderer;
mod preview_status;
#[cfg(any(windows, test))]
mod preview_schedule;
#[cfg(windows)]
mod window_chrome;
#[cfg(windows)]
mod preview_media;

use project_schema::{AppError, CommandStackState, Project, ViewportRect};
use std::sync::{atomic::AtomicBool, Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use tauri::{Emitter, Manager, State, WindowEvent};

#[derive(Clone, Default)]
struct ViewportStore(Arc<RwLock<Option<ViewportRect>>>);

struct PreviewFps(std::sync::atomic::AtomicU32);

impl Default for PreviewFps {
    fn default() -> Self {
        Self(std::sync::atomic::AtomicU32::new(30))
    }
}

// Local UI preference only: never written to Project or its export profile.
#[tauri::command]
#[specta::specta]
fn set_preview_fps(fps: u32, preview: State<'_, PreviewFps>) -> Result<(), AppError> {
    if fps != 30 && fps != 60 {
        return Err(AppError::validation("preview FPS must be 30 or 60"));
    }
    preview.0.store(fps, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
#[specta::specta]
fn set_viewport_rect(
    rect: ViewportRect,
    viewport: State<'_, ViewportStore>,
) -> Result<(), AppError> {
    rect.validate()?;
    let mut current = viewport
        .0
        .write()
        .map_err(|_| AppError::new("viewport_state", "viewport state is unavailable"))?;
    *current = Some(rect);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _=render_engine::graph::EXPRESSION.set(script_runtime::evaluate);
    let specta = binding_builder();

    #[cfg(debug_assertions)]
    export_bindings();

    tauri::Builder::default()
        .manage(exports::RenderQueue::new())
        .manage(inspector::Journal::default())
        .manage(ViewportStore::default())
        .manage(PreviewFps::default())
        .manage(preview_status::PreviewStatus::default())
        .manage(editor::EditorState::default())
        .manage(dj_remix::RemixState::default())
        .manage(editor::MicState::default())
        .invoke_handler(specta.invoke_handler())
        .setup(|app| {
            #[cfg(target_os = "windows")]
            {
                let window = app.get_webview_window("main").ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "main Tauri window was not created",
                    )
                })?;
                let hwnd = window.hwnd()?.0 as isize;
                window_chrome::apply(hwnd as windows_sys::Win32::Foundation::HWND);
                let viewport = app.state::<ViewportStore>().inner().clone();
                let app_handle = app.handle().clone();
                let renderer_stop = Arc::new(AtomicBool::new(false));
                let thread_stop = Arc::clone(&renderer_stop);
                let thread_slot: Arc<Mutex<Option<JoinHandle<()>>>> = Arc::default();
                let renderer_thread = std::thread::Builder::new()
                    .name("dx12-viewport-renderer".to_owned())
                    .spawn(move || renderer::run(hwnd, viewport, app_handle, thread_stop))
                    .map_err(|error| {
                        std::io::Error::other(format!("could not start DX12 renderer: {error}"))
                    })?;
                if let Ok(mut guard) = thread_slot.lock() {
                    *guard = Some(renderer_thread);
                }
                let event_stop = Arc::clone(&renderer_stop);
                let event_thread = Arc::clone(&thread_slot);
                let scale_handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
                        let _ = scale_handle.emit("viewport-scale-changed", *scale_factor);
                    }
                    if matches!(event, WindowEvent::CloseRequested { .. }) {
                        scale_handle.state::<exports::RenderQueue>().shutdown();
                        event_stop.store(true, std::sync::atomic::Ordering::Release);
                        if let Ok(mut guard) = event_thread.lock() {
                            if let Some(thread) = guard.take() {
                                let _ = thread.join();
                            }
                        }
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Tauri runtime failed");
}

fn binding_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            set_viewport_rect,
            set_preview_fps,
            preview_status::watch_preview,
            file_picker::choose_scene_image,
            file_picker::choose_loop_video,
            file_picker::loop_video_poster,
            file_picker::choose_audio_file,
            file_picker::choose_font_file,
            file_picker::choose_export_file,
            dj_remix::dj_estimate_bpm,
            dj_remix::choose_dj_remix_file,
            dj_remix::dj_render_remix,
            dj_remix::dj_audition_remix,
            text::text_fonts,
            text::text_import_font,
            text::text_parse,
            text::text_serialize,
            inspector::analyze_media, inspector::validate_code, inspector::editor_commit, inspector::recover_project,
            editor::editor_connect,
            editor::editor_audio,
            editor::editor_mic,
            editor::editor_mic_stop,
            editor::editor_update,
            editor::editor_transport,
            exports::load_export_project,
            exports::enqueue_export,
            exports::cancel_export
        ])
        .error_handling(tauri_specta::ErrorHandlingMode::Result)
        .typ::<ViewportRect>()
        .typ::<Project>()
        .typ::<CommandStackState>()
}

/// Generate frontend wrappers and DTOs from the Rust command registry.
pub fn export_bindings() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/types/bindings.ts");
    binding_builder()
        .export(specta_typescript::Typescript::default(), path)
        .expect("export shared Rust types and commands");
}
