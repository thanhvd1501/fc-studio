use project_schema::BlendMode;
use wgpu::{BlendComponent, BlendFactor::*, BlendOperation, BlendState};

/// Inputs are premultiplied. Overlay reads the backdrop in WGSL.
pub fn blend_state(mode: BlendMode) -> BlendState {
    let (src_factor, dst_factor) = match mode {
        BlendMode::Normal => (One, OneMinusSrcAlpha),
        BlendMode::Screen => (One, OneMinusSrc),
        BlendMode::Add => (One, One),
        BlendMode::Multiply => (Dst, OneMinusSrcAlpha),
        BlendMode::Overlay => return BlendState::REPLACE,
    };
    BlendState {
        color: BlendComponent {
            src_factor,
            dst_factor,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent::OVER,
    }
}
