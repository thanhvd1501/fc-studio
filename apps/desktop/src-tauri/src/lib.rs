mod renderer;

use project_schema::{AppError, CommandStackState, Project, ViewportRect};
use std::sync::{atomic::AtomicBool, Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use tauri::{Emitter, Manager, State, WindowEvent};

#[derive(Clone, Default)]
struct ViewportStore(Arc<RwLock<Option<ViewportRect>>>);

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
    let specta = binding_builder();

    #[cfg(debug_assertions)]
    export_bindings();

    tauri::Builder::default()
        .manage(ViewportStore::default())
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
        .commands(tauri_specta::collect_commands![set_viewport_rect])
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
