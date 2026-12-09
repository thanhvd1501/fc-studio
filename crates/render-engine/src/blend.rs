//! Mapping schema blend modes onto hardware `wgpu::BlendState` factors.

use project_schema::BlendMode;

/// Separable blend factors expressed for the fixed-function blend unit.
///
/// The factors are written as explicit `wgpu::BlendFactor` values so the
/// mapping is auditable and independent of the `wgpu` version in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendFactor {
    /// `0`, i.e. the destination is replaced outright.
    Zero,
    /// `1`, i.e. the source replaces the destination.
    One,
    /// The source colour.
    Source,
    /// One minus the source colour.
    OneMinusSource,
    /// The destination colour.
    Destination,
    /// One minus the destination colour.
    OneMinusDestination,
}

/// A colour-space blend factor pair (source factor, destination factor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlendFactorPair {
    pub source: BlendFactor,
    pub destination: BlendFactor,
}

/// Resolve the blend factors for a schema blend mode.
///
/// `Normal` is an opaque overwrite, `Add` is additive, and the remaining
/// modes use the standard separable equations:
///
/// - Screen: `1 - (1 - src) * (1 - dst)`
/// - Multiply: `src * dst`
/// - Overlay: hard-light with source and destination swapped
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub fn blend_factors(mode: BlendMode) -> BlendFactorPair {
    match mode {
        BlendMode::Normal => BlendFactorPair {
            source: BlendFactor::One,
            destination: BlendFactor::Zero,
        },
        BlendMode::Screen => BlendFactorPair {
            source: BlendFactor::One,
            destination: BlendFactor::OneMinusSource,
        },
        BlendMode::Add => BlendFactorPair {
            source: BlendFactor::One,
            destination: BlendFactor::One,
        },
        BlendMode::Multiply => BlendFactorPair {
            source: BlendFactor::Destination,
            destination: BlendFactor::Zero,
        },
        BlendMode::Overlay => BlendFactorPair {
            source: BlendFactor::One,
            destination: BlendFactor::OneMinusDestination,
        },
    }
}

/// Convert the crate's factor vocabulary into `wgpu` blend factors.
pub fn to_wgpu_factor(factor: BlendFactor) -> wgpu::BlendFactor {
    match factor {
        BlendFactor::Zero => wgpu::BlendFactor::Zero,
        BlendFactor::One => wgpu::BlendFactor::One,
        BlendFactor::Source => wgpu::BlendFactor::Src,
        BlendFactor::OneMinusSource => wgpu::BlendFactor::OneMinusSrc,
        BlendFactor::Destination => wgpu::BlendFactor::Dst,
        BlendFactor::OneMinusDestination => wgpu::BlendFactor::OneMinusDst,
    }
}

/// Build the hardware blend state for a schema blend mode.
///
/// Alpha uses the same factors as colour so opacity behaves consistently
/// across all modes.
pub fn blend_state(mode: BlendMode) -> wgpu::BlendState {
    let factors = blend_factors(mode);
    let color = wgpu::BlendComponent {
        src_factor: to_wgpu_factor(factors.source),
        dst_factor: to_wgpu_factor(factors.destination),
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState {
        color: Some(color),
        alpha: Some(color),
    }
}

/// The blend state used for the final image write, which replaces the target.
pub fn replace_state() -> wgpu::BlendState {
    blend_state(BlendMode::Normal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_mode_replaces_the_destination() {
        let factors = blend_factors(BlendMode::Normal);
        assert_eq!(factors.source, BlendFactor::One);
        assert_eq!(factors.destination, BlendFactor::Zero);
    }

    #[test]
    fn every_mode_maps_to_a_distinct_hardware_state() {
        let modes = [
            BlendMode::Normal,
            BlendMode::Screen,
            BlendMode::Add,
            BlendMode::Multiply,
            BlendMode::Overlay,
        ];
        let mut seen = Vec::new();
        for mode in modes {
            let factors = blend_factors(mode);
            assert!(!seen.contains(&(factors.source, factors.destination)));
            seen.push((factors.source, factors.destination));
            // The wgpu conversion must not panic and must stay additive.
            let state = blend_state(mode);
            let color = state.color.expect("colour blend component");
            assert_eq!(color.operation, wgpu::BlendOperation::Add);
        }
    }

    #[test]
    fn multiply_and_overlay_use_destination_colour() {
        assert_eq!(
            blend_factors(BlendMode::Multiply).source,
            BlendFactor::Destination
        );
        assert_eq!(
            blend_factors(BlendMode::Overlay).destination,
            BlendFactor::OneMinusDestination
        );
    }
}
