use crate::{
    blend::blend_state,
    shaders::{self, ShaderProgram},
};
use project_schema::{AppError, BlendMode};
use std::{collections::HashMap, path::Path};
use wgpu::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Stage {
    Background,
    Scene,
    Director,
    Particles,
    Layer,
    Screen,
    Add,
    Multiply,
    Overlay,
    Down,
    Up,
    Post,
    Output,
}

impl Stage {
    pub fn layer(mode: BlendMode) -> Self {
        match mode {
            BlendMode::Normal => Self::Layer,
            BlendMode::Screen => Self::Screen,
            BlendMode::Add => Self::Add,
            BlendMode::Multiply => Self::Multiply,
            BlendMode::Overlay => Self::Overlay,
        }
    }
}

pub(crate) type Sources = HashMap<String, String>;
pub(crate) fn embedded() -> Sources {
    let mut files = Sources::from([
        ("globals.wgsl".into(), shaders::GLOBALS_WGSL.into()),
        ("fullscreen.wgsl".into(), shaders::FULLSCREEN_WGSL.into()),
    ]);
    for program in ShaderProgram::ALL {
        files.extend(
            shaders::parts(program)
                .iter()
                .map(|&(k, v)| (k.into(), v.into())),
        );
        files.insert(program.file_name().into(), program.embedded_source().into());
    }
    files.insert("particles.wgsl".into(), crate::particles::SOURCE.into());
    files
}

pub(crate) fn compile(
    device: &Device,
    layout: &PipelineLayout,
    format: TextureFormat,
    files: &Sources,
) -> Result<HashMap<Stage, RenderPipeline>, AppError> {
    use Stage::*;
    let mut pipelines = HashMap::new();
    for program in ShaderProgram::ALL {
        let mut names = vec!["globals.wgsl", "fullscreen.wgsl"];
        names.extend(shaders::parts(program).iter().map(|(name, _)| *name));
        names.push(program.file_name());
        let segments: Vec<_> = names.iter().map(|name| files[*name].as_str()).collect();
        let source = segments.join("\n");
        naga::front::wgsl::parse_str(&source).map_err(|error| {
            let location = error.location(&source);
            let mut line = location.map_or(1, |p| p.line_number);
            let column = location.map_or(1, |p| p.line_position);
            let mut file = names[2];
            for (name, segment) in names.into_iter().zip(segments) {
                let count = segment.bytes().filter(|b| *b == b'\n').count() as u32 + 1;
                if line <= count {
                    file = name;
                    break;
                }
                line -= count;
            }
            AppError::new(
                "shader",
                format!("{file}:{line}:{column}: {}", error.message()),
            )
        })?;
        device.push_error_scope(ErrorFilter::Validation);
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some(program.file_name()),
            source: ShaderSource::Wgsl(source.into()),
        });
        let variants: &[(Stage, &str, Option<BlendMode>)] = match program {
            ShaderProgram::Scene => &[(Scene, "fs_main", None)],
            ShaderProgram::Director => &[(Director, "fs_main", None)],
            ShaderProgram::Background => &[(Background, "fs_main", None)],
            ShaderProgram::Layer => &[
                (Layer, "fs_main", Some(BlendMode::Normal)),
                (Screen, "fs_main", Some(BlendMode::Screen)),
                (Add, "fs_main", Some(BlendMode::Add)),
                (Multiply, "fs_main", Some(BlendMode::Multiply)),
                (Overlay, "fs_main", Some(BlendMode::Overlay)),
            ],
            ShaderProgram::PostFx => &[
                (Down, "downsample", None),
                (Up, "upsample", None),
                (Post, "fs_main", None),
            ],
            ShaderProgram::Output => &[(Output, "fs_main", None)],
        };
        for &(stage, entry, blend) in variants {
            pipelines.insert(
                stage,
                device.create_render_pipeline(&RenderPipelineDescriptor {
                    label: Some(program.file_name()),
                    layout: Some(layout),
                    vertex: VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(FragmentState {
                        module: &module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: &[Some(ColorTargetState {
                            format: if stage == Output {
                                format
                            } else {
                                TextureFormat::Rgba16Float
                            },
                            blend: blend.map(blend_state),
                            write_mask: ColorWrites::ALL,
                        })],
                    }),
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview: None,
                    cache: None,
                }),
            );
        }
        if let Some(error) = pollster::block_on(device.pop_error_scope()) {
            return Err(AppError::new(
                "shader",
                format!("{}: {error}", program.file_name()),
            ));
        }
    }
    Ok(pipelines)
}

pub(crate) fn read_change(path: &Path, sources: &mut Sources) -> Result<bool, AppError> {
    let Some(slot) = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| sources.get_mut(n))
    else {
        return Ok(false);
    };
    let next = std::fs::read_to_string(path)
        .map_err(|e| AppError::new("shader", format!("{}: {e}", path.display())))?;
    if *slot == next {
        return Ok(false);
    }
    *slot = next;
    Ok(true)
}
