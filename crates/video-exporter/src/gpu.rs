use super::*;
use std::{io::Write, sync::mpsc};
use wgpu::*;

pub(crate) struct Gpu {
    pub device: Device,
    pub queue: Queue,
    graph: RenderGraph,
    pipeline: ComputePipeline,
    packed: Buffer,
    size: (u32, u32),
}

impl Gpu {
    pub fn new((width, height): (u32, u32)) -> Result<Self, AppError> {
        let instance = Instance::new(&InstanceDescriptor {
            backends: if cfg!(windows) {
                Backends::DX12
            } else {
                Backends::PRIMARY
            },
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .ok_or_else(|| error("no headless graphics adapter"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None))
                .map_err(error)?;
        let graph = RenderGraph::new(
            &device,
            &queue,
            width,
            height,
            TextureFormat::Rgba8UnormSrgb,
        )?;
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("BT.709 NV12"),
            source: ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/export_nv12.wgsl").into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("Pack NV12"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let packed = device.create_buffer(&BufferDescriptor {
            label: Some("packed NV12"),
            size: u64::from(width) * u64::from(height) * 3 / 2,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Ok(Self {
            device,
            queue,
            graph,
            pipeline,
            packed,
            size: (width, height),
        })
    }

    fn submit(
        &mut self,
        slot: &Buffer,
        plan: &render_engine::graph::FramePlan,
        inputs: &FrameInputs,
    ) -> Result<SubmissionIndex, AppError> {
        let view = self.graph.render_hdr(plan, inputs)?.clone();
        Ok(self.pack(&view, slot))
    }

    fn pack(&self, view: &TextureView, slot: &Buffer) -> SubmissionIndex {
        let group = self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: self.packed.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(self.size.0.div_ceil(32), self.size.1.div_ceil(16), 1);
        }
        encoder.copy_buffer_to_buffer(&self.packed, 0, slot, 0, self.packed.size());
        self.queue.submit([encoder.finish()])
    }

    pub fn stream(
        &mut self,
        mut sink: impl Write + Send,
        project: &Project,
        table: Option<&audio_engine::AudioFrameTable>,
        media: &mut crate::media::Sources,
        frames: u32,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u32),
    ) -> Result<(), AppError> {
        let (free, available) = mpsc::channel();
        let (pending, jobs) = mpsc::channel::<(
            Buffer,
            SubmissionIndex,
            mpsc::Receiver<Result<(), BufferAsyncError>>,
        )>();
        for _ in 0..3 {
            free.send(self.device.create_buffer(&BufferDescriptor {
                label: Some("NV12 staging"),
                size: self.packed.size(),
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }))
            .map_err(error)?;
        }
        std::thread::scope(|scope| {
            let device = self.device.clone();
            let writer = scope.spawn(move || -> Result<(), AppError> {
                for (slot, index, mapped) in jobs {
                    device.poll(Maintain::WaitForSubmissionIndex(index));
                    mapped.recv().map_err(error)?.map_err(error)?;
                    check_cancel(cancel)?;
                    // Bound each Windows pipe write even for a 12 MiB UHD frame.
                    for chunk in slot.slice(..).get_mapped_range().chunks(1024 * 1024) {
                        sink.write_all(chunk)
                            .map_err(|e| error(format!("FFmpeg stdin: {e}")))?;
                    }
                    slot.unmap();
                    if free.send(slot).is_err() {
                        break;
                    }
                }
                Ok(())
            });
            let render = (|| {
                if let Some(body) = &project.layer_shader {
                    self.graph.set_layer_shader(Some(body))?;
                }
                for i in 0..frames {
                    check_cancel(cancel)?;
                    let slot = available.recv().map_err(error)?;
                    let plan = plan_frame(project, i, table)?;
                    let inputs = media.frame(&self.queue, &plan, i)?;
                    let index = self.submit(&slot, &plan, &inputs)?;
                    let (tx, rx) = mpsc::channel();
                    slot.slice(..).map_async(MapMode::Read, move |result| {
                        let _ = tx.send(result);
                    });
                    pending.send((slot, index, rx)).map_err(error)?;
                    progress(i + 1);
                }
                Ok(())
            })();
            drop(pending);
            writer
                .join()
                .map_err(|_| error("readback worker stopped"))??;
            render
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_and_export_match_after_a_seek_for_every_transition(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use project_schema::{TransitionClip, TransitionKind, TransitionStyle};
        let mut gpu = Gpu::new((96, 64))?;
        let mut preview = RenderGraph::new(
            &gpu.device,
            &gpu.queue,
            96,
            64,
            TextureFormat::Rgba8UnormSrgb,
        )?;
        let output = gpu
            .device
            .create_texture(&TextureDescriptor {
                label: None,
                size: Extent3d {
                    width: 96,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8UnormSrgb,
                usage: TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let slot = gpu.device.create_buffer(&BufferDescriptor {
            label: None,
            size: 96 * 64 * 3 / 2,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let read = |device: &Device,
                    index: SubmissionIndex|
         -> Result<Vec<u8>, Box<dyn std::error::Error>> {
            let (tx, rx) = mpsc::channel();
            slot.slice(..).map_async(MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            device.poll(Maintain::WaitForSubmissionIndex(index));
            rx.recv()??;
            let data = slot.slice(..).get_mapped_range().to_vec();
            slot.unmap();
            Ok(data)
        };
        let masters: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../assets/presets/masters.json"))?;
        let transitions: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../assets/presets/transitions.json"))?;
        let mut families = std::collections::HashSet::new();
        let mut project = Project::default();
        project.compositions[0].duration_ms = 1000;
        let inputs = FrameInputs::default();
        for t in transitions {
            let style: TransitionStyle = serde_json::from_value(t["style"].clone())?;
            if !families.insert(style.family as u32) {
                continue;
            }
            project.scene_fx = Some(serde_json::from_value(
                masters[families.len() % masters.len()]["scene"].clone(),
            )?);
            project.transitions = vec![TransitionClip {
                id: "test".into(),
                from_layer_id: String::new(),
                to_layer_id: String::new(),
                start_ms: 0,
                end_ms: 1000,
                duration_ms: 1000,
                transition: TransitionKind::Custom,
                intensity: 0.85,
                style: Some(style),
            }];
            let mut plan = render_engine::graph::plan_frame(&project, 24, None)?;
            plan.globals.beat.bass = 0.8;
            plan.globals.beat.onset = 0.5;
            let later = render_engine::graph::plan_frame(&project, 54, None)?;
            preview.render(&later, &inputs, &output, None)?;
            preview.render(&plan, &inputs, &output, None)?;
            let preview_bytes = read(
                &gpu.device,
                gpu.pack(preview.hdr_output().ok_or("missing HDR")?, &slot),
            )?;
            let index = gpu.submit(&slot, &plan, &inputs)?;
            assert_eq!(
                preview_bytes,
                read(&gpu.device, index)?,
                "{:?}",
                style.family
            );
            plan.transition = [0.; 4];
            let index = gpu.submit(&slot, &plan, &inputs)?;
            assert_ne!(
                preview_bytes,
                read(&gpu.device, index)?,
                "inactive {:?}",
                style.family
            );
        }
        assert_eq!(families.len(), 12);
        Ok(())
    }

    #[test]
    fn packs_luma_rows_and_averages_chroma() -> Result<(), AppError> {
        let gpu = Gpu::new((4, 2))?;
        let size = Extent3d {
            width: 4,
            height: 2,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        // Linear RGB test pattern (binary16 zero/one). Left block mixes red
        // and black; right block mixes white and black, so its chroma is neutral.
        let red = [0x3c00u16, 0, 0, 0x3c00];
        let white = [0x3c00; 4];
        let black = [0, 0, 0, 0x3c00];
        let bytes: Vec<u8> = [red, black, white, black, black, red, black, white]
            .into_iter()
            .flatten()
            .flat_map(u16::to_le_bytes)
            .collect();
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(32),
                rows_per_image: Some(2),
            },
            size,
        );
        let slot = gpu.device.create_buffer(&BufferDescriptor {
            label: None,
            size: 12,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let index = gpu.pack(&texture.create_view(&Default::default()), &slot);
        let (tx, rx) = mpsc::channel();
        slot.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        gpu.device.poll(Maintain::WaitForSubmissionIndex(index));
        rx.recv().map_err(error)?.map_err(error)?;
        let v = 1.099 * ((2.51f64 + 0.03) / (2.43 + 0.59 + 0.14)).powf(0.45) - 0.099;
        let y_red = (16.0 + 219.0 * 0.2126 * v).round() as u8;
        let y_white = (16.0 + 219.0 * v).round() as u8;
        let u = (128.0 - 112.0 * 0.2126 * v / 1.8556).round() as u8;
        let cr = (128.0 + 112.0 * (1.0 - 0.2126) * v / 1.5748).round() as u8;
        assert_eq!(
            &*slot.slice(..).get_mapped_range(),
            &[y_red, 16, y_white, 16, 16, y_red, 16, y_white, u, cr, 128, 128]
        );
        slot.unmap();
        Ok(())
    }
}
