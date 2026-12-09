#[cfg(target_os = "windows")]
mod windows_renderer {
    use crate::ViewportStore;
    use raw_window_handle::{
        RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
    };
    use std::{num::NonZeroIsize, time::Duration};
    use tauri::{AppHandle, Emitter};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::GetClientRect,
    };

    #[repr(C)]
    #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
    struct FrameUniform {
        seconds: f32,
        _padding: f32,
        width: f32,
        height: f32,
    }

    const GRADIENT_SHADER: &str = r#"
struct Frame {
    seconds: f32,
    _padding: f32,
    width: f32,
    height: f32,
};
@group(0) @binding(0) var<uniform> frame: Frame;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    return vec4<f32>(positions[index], 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = position.xy / vec2<f32>(max(frame.width, 1.0), max(frame.height, 1.0));
    let wave = 0.5 + 0.5 * sin(frame.seconds * 0.8 + uv.x * 5.0 + uv.y * 3.0);
    let color_a = vec3<f32>(0.12, 0.30, 0.66);
    let color_b = vec3<f32>(0.62, 0.16, 0.48);
    let color = mix(color_a, color_b, wave);
    return vec4<f32>(color * (0.72 + uv.y * 0.22), 1.0);
}
"#;

    pub fn run(
        hwnd: isize,
        viewport: ViewportStore,
        app: AppHandle,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        if let Err(error) = render(hwnd, viewport, &stop) {
            let _ = app.emit("viewport-renderer-error", error);
        }
    }

    fn render(
        hwnd: isize,
        viewport: ViewportStore,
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
                .or_else(|| capabilities.formats.first().copied())
                .ok_or("DX12 surface reports no supported format")?;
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
                view_formats: vec![],
            };
            surface.configure(&device, &config);

            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("moving viewport gradient"),
                source: wgpu::ShaderSource::Wgsl(GRADIENT_SHADER.into()),
            });
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("viewport animation uniform"),
                size: std::mem::size_of::<FrameUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("viewport animation bind layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viewport animation bind group"),
                layout: &bind_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                }],
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("viewport gradient pipeline layout"),
                bind_group_layouts: &[&bind_layout],
                push_constant_ranges: &[],
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("viewport gradient pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
            let mut animation_frame = 0_u64;
            let mut last_size = (width, height);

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
                queue.write_buffer(
                    &uniform,
                    0,
                    bytemuck::bytes_of(&FrameUniform {
                        seconds: animation_frame as f32 / 120.0,
                        _padding: 0.0,
                        width: width as f32,
                        height: height as f32,
                    }),
                );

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
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("viewport gradient frame"),
                });
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("viewport gradient"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.025,
                                    g: 0.035,
                                    b: 0.065,
                                    a: 1.0,
                                }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    if let Some((x, y, clip_width, clip_height)) = clip {
                        pass.set_scissor_rect(x, y, clip_width, clip_height);
                        pass.draw(0..3, 0..1);
                    }
                }
                queue.submit(Some(encoder.finish()));
                frame.present();
                animation_frame = animation_frame.wrapping_add(1);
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
