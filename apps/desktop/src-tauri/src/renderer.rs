#[cfg(target_os = "windows")]
mod windows_renderer {
    use crate::ViewportStore;
    use raw_window_handle::{
        RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
    };
    use std::{num::NonZeroIsize, time::Duration};
    use tauri::{AppHandle, Emitter, Manager};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::GetClientRect,
    };

    pub fn run(
        hwnd: isize,
        viewport: ViewportStore,
        app: AppHandle,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        if let Err(error) = render(hwnd, viewport, &app, &stop) {
            let _ = app.emit("viewport-renderer-error", error);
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
                    wgpu::CompositeAlphaMode::PreMultiplied,
                    wgpu::CompositeAlphaMode::PostMultiplied,
                    wgpu::CompositeAlphaMode::Opaque,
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
            let watcher = if directory.is_dir() {
                let watcher = render_engine::hotreload::ShaderWatcher::start(&directory)
                    .map_err(|e| e.to_string())?;
                let files = std::fs::read_dir(&directory)
                    .map_err(|e| e.to_string())?
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .collect::<Vec<_>>();
                if let Err(e) = graph.reload(files) {
                    let _ = app.emit("viewport-renderer-error", e.message);
                }
                Some(watcher)
            } else {
                None
            };
            let mut last_present = std::time::Instant::now();
            let mut last_size = (width, height);
            let mut media = crate::preview_media::PreviewMedia::new().map_err(|e|e.message)?;
            let mut media_error = String::new();

            while !stop.load(std::sync::atomic::Ordering::Acquire) {
                let mut current_client = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if unsafe { GetClientRect(hwnd, &mut current_client) } == 0 {
                    return Err("Tauri host window is no longer available".to_owned());
                }
                width = (current_client.right - current_client.left).max(0) as u32;
                height = (current_client.bottom - current_client.top).max(0) as u32;
                if width == 0 || height == 0 {
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }
                if (width, height) != last_size {
                    config.width = width;
                    config.height = height;
                    surface.configure(&device, &config);
                    last_size = (width, height);
                }

                let accepted = viewport.0.read().ok().and_then(|guard| (*guard).clone());
                let Some(rect) = accepted else {
                    std::thread::sleep(Duration::from_millis(8));
                    continue;
                };
                let clip = rect.physical_clip(width, height);
                if let Some(watcher) = &watcher {
                    let changes = std::iter::from_fn(|| watcher.try_next_change())
                        .collect::<std::collections::HashSet<_>>();
                    if !changes.is_empty() {
                        match graph.reload(changes) {
                            Err(e) => {
                                let _ = app.emit("viewport-renderer-error", e.message);
                            }
                            Ok(()) => {
                                let _ = app.emit("viewport-renderer-error", "");
                            }
                        }
                    }
                }
                let frame = match surface.get_current_texture() {
                    Ok(frame) => frame,
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        surface.configure(&device, &config);
                        continue;
                    }
                    Err(wgpu::SurfaceError::Timeout) => continue,
                    Err(wgpu::SurfaceError::OutOfMemory) => {
                        return Err("DX12 surface ran out of memory".to_owned());
                    }
                    Err(error) => return Err(format!("DX12 surface failed: {error}")),
                };
                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
                    format: Some(output_format),
                    ..Default::default()
                });
                if let Some((_, _, w, h)) = clip {
                    graph.resize(w, h).map_err(|e| e.message)?;
                    let state = app.state::<crate::editor::EditorState>();
                    let mut session = state.0.lock().map_err(|_| "Editor unavailable")?;
                    let elapsed = last_present.elapsed().as_secs_f32();
                    session.frame(1.0 / elapsed.max(0.0001));
                    last_present = std::time::Instant::now();
                    let project = &session.project;
                    let fps = project.compositions.iter().find(|c| c.id == project.main_composition_id).map_or(60.0, |c| c.frame_rate);
                    let animation_frame = (session.position as f64 * fps as f64 / 1000.0) as u32;
                    let analysis = if !project.audio_settings.enabled {None}
                        else if project.audio_settings.eq_enabled {session.filtered_analysis.as_ref().or(session.analysis.as_ref())}
                        else {session.analysis.as_ref()};
                    let mut plan = render_engine::graph::plan_frame(project, animation_frame, analysis)
                        .map_err(|e| e.message)?;
                    let background = project.quick_metadata.background_media.clone();
                    let depth=project.depth_path().map(str::to_owned);
                    let shader=project.layer_shader.clone();
                    drop(session);
                    if shader!=last_shader {
                        if let Err(e)=graph.set_layer_shader(shader.as_deref()){let _=app.emit("viewport-renderer-error",e.message);}
                        last_shader=shader;
                    }
                    let inputs = match media.frame(background.as_deref(),depth.as_deref(), &mut plan, &device, &queue) {
                        Ok((inputs, warning)) => {
                            let message = warning.map_or_else(String::new, |warning| warning.message);
                            if media_error != message {
                                media_error = message;
                                let _ = app.emit("viewport-renderer-error", &media_error);
                            }
                            inputs
                        }
                        Err(err) => {
                            if media_error != err.message {
                                media_error = err.message;
                                let _ = app.emit("viewport-renderer-error", &media_error);
                            }
                            Default::default()
                        }
                    };
                    graph
                        .render(&plan, &inputs, &view, clip)
                        .map_err(|e| e.message)?;
                } else {
                    let mut encoder = device.create_command_encoder(&Default::default());
                    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    queue.submit([encoder.finish()]);
                }
                frame.present();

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
