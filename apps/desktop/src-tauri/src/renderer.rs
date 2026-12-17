#[cfg(target_os = "windows")]
mod windows_renderer {
    use crate::{
        preview_schedule::PreviewSchedule,
        preview_status::{PreviewState, PreviewStatus},
        PreviewFps, ViewportStore,
    };
    use raw_window_handle::{
        RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
    };
    use std::{num::NonZeroIsize, sync::atomic::Ordering, time::{Duration, Instant}};
    use tauri::{AppHandle, Emitter, Manager};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{GetClientRect, IsIconic, IsWindowVisible},
    };

    pub fn run(
        hwnd: isize,
        viewport: ViewportStore,
        app: AppHandle,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        // An uncaptured wgpu validation error can unwind this thread without
        // shutting down the WebView. Never leave a hole into the desktop.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            render(hwnd, viewport, &app, &stop)
        }));
        let message = match result {
            Ok(Ok(())) => return,
            Ok(Err(message)) => message,
            Err(_) => "DX12 preview stopped unexpectedly".to_owned(),
        };
        if !stop.load(std::sync::atomic::Ordering::Acquire) {
            app.state::<PreviewStatus>().publish(PreviewState::Failed { message });
        }
    }

    fn render(
        hwnd: isize,
        viewport: ViewportStore,
        app: &AppHandle,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        let hwnd = hwnd as HWND;
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(());
        }
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        let mut window_handle = Win32WindowHandle::new(
            NonZeroIsize::new(hwnd as isize).ok_or("Tauri returned a null window handle")?,
        );
        window_handle.hinstance = NonZeroIsize::new(module as isize);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });
        // Safety: the renderer thread is joined from Tauri's CloseRequested
        // handler, so the host HWND remains alive until this surface is dropped.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
                raw_window_handle: RawWindowHandle::Win32(window_handle),
            })
        }
        .map_err(|error| format!("could not create DX12 host surface: {error}"))?;

        pollster::block_on(async move {
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: Some(&surface),
                })
                .await
                .ok_or("no DX12 adapter is available")?;
            let (device, queue) = adapter
                .request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("Music Visualizer DX12 device"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::default(),
                        memory_hints: wgpu::MemoryHints::Performance,
                    },
                    None,
                )
                .await
                .map_err(|error| format!("could not create DX12 device: {error}"))?;

            let capabilities = surface.get_capabilities(&adapter);
            let format = capabilities
                .formats
                .iter()
                .copied()
                .find(|format| format.is_srgb())
                .or_else(|| {
                    capabilities
                        .formats
                        .iter()
                        .copied()
                        .find(|f| f.add_srgb_suffix().is_srgb())
                })
                .ok_or("DX12 surface reports no supported format")?;
            let output_format = format.add_srgb_suffix();
            let present_mode = if capabilities
                .present_modes
                .contains(&wgpu::PresentMode::Fifo)
            {
                wgpu::PresentMode::Fifo
            } else {
                *capabilities
                    .present_modes
                    .first()
                    .ok_or("DX12 surface reports no present mode")?
            };
            let mut client = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if unsafe { GetClientRect(hwnd, &mut client) } == 0 {
                return Err("could not read the Tauri client bounds".to_owned());
            }
            let mut width = (client.right - client.left).max(1) as u32;
            let mut height = (client.bottom - client.top).max(1) as u32;
            let mut config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width,
                height,
                present_mode,
                desired_maximum_frame_latency: 1,
                alpha_mode: [
                    // WebView2 needs transparency, not the underlying HWND.
                    wgpu::CompositeAlphaMode::Opaque,
                    wgpu::CompositeAlphaMode::PreMultiplied,
                    wgpu::CompositeAlphaMode::PostMultiplied,
                ]
                .into_iter()
                .find(|mode| capabilities.alpha_modes.contains(mode))
                .ok_or("DX12 surface reports no supported alpha mode")?,
                view_formats: if output_format != format {
                    vec![output_format]
                } else {
                    vec![]
                },
            };
            surface.configure(&device, &config);

            let mut graph = render_engine::RenderGraph::new(&device, &queue, 1, 1, output_format)
                .map_err(|e| e.message)?;
            let source_dir =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/shaders");
            let installed_dir = std::env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(|dir| dir.join("assets/shaders")));
            let directory = installed_dir
                .filter(|dir| dir.is_dir())
                .unwrap_or(source_dir);
            let mut last_shader = None;
            // Shader sources are embedded. Restricted install locations may
            // prevent directory enumeration or watching; neither is required
            // to render the first frame.
            let watcher = if directory.is_dir() {
                if let Ok(files) = std::fs::read_dir(&directory) {
                    let paths = files.filter_map(Result::ok).map(|e| e.path());
                    if let Err(e) = graph.reload(paths) {
                        let _ = app.emit("viewport-renderer-error", e.message);
                    }
                }
                render_engine::hotreload::ShaderWatcher::start(&directory).ok()
            } else {
                None
            };
            let mut schedule = PreviewSchedule::default();
            let mut last_size = (width, height);
            let mut last_clip = None;
            let mut media = crate::preview_media::PreviewMedia::new().map_err(|e| e.message)?;
            let mut media_error = String::new();
            let mut poll_media = false;
            let mut next_media_poll = Instant::now();
            let status = app.state::<PreviewStatus>();
            let editor = app.state::<crate::editor::EditorState>();
            let preview_fps = app.state::<PreviewFps>();

            while !stop.load(Ordering::Acquire) {
                let now = Instant::now();
                let fps = schedule.recent_fps(now);
                // Let audio/transport advance while hidden; never touch the swap chain.
                if unsafe { IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 } {
                    schedule.invalidate();
                    editor.0.lock().map_err(|_| "Editor unavailable")?.frame(0.0);
                    std::thread::sleep(Duration::from_millis(32));
                    continue;
                }
                let mut current_client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if unsafe { GetClientRect(hwnd, &mut current_client) } == 0 {
                    return Err("Tauri host window is no longer available".to_owned());
                }
                width = (current_client.right - current_client.left).max(0) as u32;
                height = (current_client.bottom - current_client.top).max(0) as u32;
                let clip = viewport.0.read().ok().and_then(|guard| {
                    guard.as_ref().and_then(|rect| rect.physical_clip(width, height))
                });
                let Some((_, _, w, h)) = clip else {
                    if last_clip.take().is_some() {
                        schedule.invalidate();
                        status.publish(PreviewState::Loading);
                    }
                    editor.0.lock().map_err(|_| "Editor unavailable")?.frame(0.0);
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                };
                if clip != last_clip {
                    last_clip = clip;
                    schedule.invalidate();
                }
                if (width, height) != last_size {
                    config.width = width;
                    config.height = height;
                    surface.configure(&device, &config);
                    last_size = (width, height);
                    schedule.invalidate();
                }
                if let Some(watcher) = &watcher {
                    let changes = std::iter::from_fn(|| watcher.try_next_change())
                        .collect::<std::collections::HashSet<_>>();
                    if !changes.is_empty() {
                        match graph.reload(changes) {
                            Err(e) => {
                                let _ = app.emit("viewport-renderer-error", e.message);
                            }
                            Ok(()) => {
                                schedule.invalidate();
                                let _ = app.emit("viewport-renderer-error", "");
                            }
                        }
                    }
                }

                let mut session = editor.0.lock().map_err(|_| "Editor unavailable")?;
                session.frame(fps);
                let playing = session.playing;
                let wait = schedule.wait(now, playing, preview_fps.0.load(Ordering::Relaxed));
                if !wait.is_zero() {
                    drop(session);
                    std::thread::sleep(wait.min(Duration::from_millis(8)));
                    continue;
                }
                let (key, eq) = session.preview_sample();
                if !schedule.needs_frame(key) && !(poll_media && now >= next_media_poll) {
                    drop(session);
                    std::thread::sleep(Duration::from_millis(if playing { 4 } else { 16 }));
                    continue;
                }

                let mut plan = session.preview_plan_at(key, eq.as_deref()).map_err(|e| e.message)?;
                let background = session.project.quick_metadata.active_background_path().map(str::to_owned);
                let depth = session.project.depth_path().map(str::to_owned);
                let shader = session.project.layer_shader.clone();
                drop(session);
                if shader != last_shader {
                    if let Err(e) = graph.set_layer_shader(shader.as_deref()) {
                        let _ = app.emit("viewport-renderer-error", e.message);
                    }
                    last_shader = shader;
                }

                // Poll image and video workers even while paused, but don't present
                // while they wait. A newly uploaded asset invalidates the held frame.
                let (inputs, warning, media_update) =
                    media.frame(background.as_deref(), depth.as_deref(), &mut plan, &device, &queue);
                let message = warning.map_or_else(String::new, |warning| warning.message);
                if media_error != message {
                    media_error = message;
                    let _ = app.emit("viewport-renderer-error", &media_error);
                    schedule.invalidate();
                }
                poll_media = media_update.pending;
                next_media_poll = Instant::now() + Duration::from_millis(24);
                if media_update.changed {
                    schedule.invalidate();
                }
                if !schedule.needs_frame(key) {
                    continue;
                }

                let started = Instant::now();
                let frame = match surface.get_current_texture() {
                    Ok(frame) => frame,
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        status.publish(PreviewState::Loading);
                        schedule.invalidate();
                        surface.configure(&device, &config);
                        std::thread::sleep(Duration::from_millis(8));
                        continue;
                    }
                    Err(wgpu::SurfaceError::Timeout) => {
                        std::thread::sleep(Duration::from_millis(8));
                        continue;
                    }
                    Err(wgpu::SurfaceError::OutOfMemory) => {
                        return Err("DX12 surface ran out of memory".to_owned());
                    }
                    Err(error) => return Err(format!("DX12 surface failed: {error}")),
                };
                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
                    format: Some(output_format),
                    ..Default::default()
                });
                graph.resize(w, h).map_err(|e| e.message)?;
                graph.render(&plan, &inputs, &view, clip).map_err(|e| e.message)?;
                frame.present();
                schedule.present(key, started, Instant::now());
                // Do not uncover the WebView fallback until a real frame is queued.
                status.publish(PreviewState::Ready);
            }
            Ok(())
        })
    }
}

#[cfg(target_os = "windows")]
pub use windows_renderer::run;

#[cfg(not(target_os = "windows"))]
pub fn run(
    _: isize,
    _: crate::ViewportStore,
    _: tauri::AppHandle,
    _: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
}
