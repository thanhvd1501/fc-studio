use project_schema::AppError;
use wgpu::*;

const COUNT: u32 = 512;
pub(crate) const SOURCE: &str = include_str!("../../../assets/shaders/particles.wgsl");

pub(crate) struct ParticleField {
    compute: ComputePipeline,
    render: RenderPipeline,
    settings: Buffer,
    instances: Buffer,
    group: BindGroup,
}

impl ParticleField {
    pub fn new(device: &Device, source: &str) -> Result<Self, AppError> {
        device.push_error_scope(ErrorFilter::Validation);
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("particles.wgsl"),
            source: ShaderSource::Wgsl(source.into()),
        });
        let compute = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("particle field"),
            layout: None,
            module: &module,
            entry_point: Some("simulate"),
            compilation_options: Default::default(),
            cache: None,
        });
        let render = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("particle sprites"),
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("sprite"),
                buffers: &[VertexBufferLayout {
                    array_stride: 32,
                    step_mode: VertexStepMode::Instance,
                    attributes: &vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("shade"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: Some(crate::blend::blend_state(project_schema::BlendMode::Add)),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            depth_stencil: None,
            primitive: Default::default(),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        if let Some(err) = pollster::block_on(device.pop_error_scope()) {
            return Err(AppError::new("shader", format!("particles.wgsl: {err}")));
        }
        let make = |size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some("particle field"),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let settings = make(48, BufferUsages::UNIFORM | BufferUsages::COPY_DST);
        let instances = make(
            u64::from(COUNT) * 32,
            BufferUsages::STORAGE | BufferUsages::VERTEX,
        );
        device.push_error_scope(ErrorFilter::Validation);
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &compute.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: settings.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: instances.as_entire_binding(),
                },
            ],
        });
        if let Some(err) = pollster::block_on(device.pop_error_scope()) {
            return Err(AppError::new("shader", format!("particles.wgsl: {err}")));
        }
        Ok(Self {
            compute,
            render,
            settings,
            instances,
            group,
        })
    }

    pub fn simulate(&self, encoder: &mut CommandEncoder, queue: &Queue, values: [[f32; 4]; 3]) {
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&values));
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.compute);
        pass.set_bind_group(0, &self.group, &[]);
        pass.dispatch_workgroups(COUNT.div_ceil(64), 1, 1);
    }

    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.render);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..6, 0..COUNT);
    }
}
