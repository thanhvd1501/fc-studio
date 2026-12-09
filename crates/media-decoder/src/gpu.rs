//! Native NV12 uploads: one full-size Y texture and one half-size interleaved UV texture.

use project_schema::AppError;

/// WGSL helpers for sampling limited-range BT.709 NV12 into nonlinear RGB then linear.
/// The `R8Unorm` and `Rg8Unorm` samples are normalized code values, not sRGB textures.
pub const NV12_TO_LINEAR_WGSL: &str = r#"
fn nv12_to_linear(y_code: f32, uv_code: vec2<f32>) -> vec3<f32> {
    let y = (y_code * 255.0 - 16.0) / 219.0;
    let uv = (uv_code * 255.0 - vec2<f32>(128.0)) / 224.0;
    let nonlinear = vec3<f32>(
        y + 1.5748 * uv.y,
        y - 0.1873 * uv.x - 0.4681 * uv.y,
        y + 1.8556 * uv.x
    );
    // Rec. 709 opto-electronic transfer function inverse, to linear-light RGB.
    let power_input = max((nonlinear + vec3<f32>(0.099)) / 1.099, vec3<f32>(0.0));
    return select(nonlinear / 4.5, pow(power_input, vec3<f32>(1.0 / 0.45)), nonlinear >= vec3<f32>(0.081));
}
"#;

/// Validated, tightly packed NV12 layout (8-bit BT.709, UV order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nv12Layout {
    width: u32,
    height: u32,
    y_bytes: usize,
    uv_bytes: usize,
}

impl Nv12Layout {
    pub fn new(width: u32, height: u32) -> Result<Self, AppError> {
        if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(AppError::validation(
                "NV12 requires nonzero, even width and height",
            ));
        }
        let y_bytes = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| AppError::validation("NV12 dimensions overflow address space"))?;
        y_bytes
            .checked_add(y_bytes / 2)
            .ok_or_else(|| AppError::validation("NV12 frame size overflows address space"))?;
        Ok(Self {
            width,
            height,
            y_bytes,
            uv_bytes: y_bytes / 2,
        })
    }

    pub fn validate_planes(&self, y: &[u8], uv: &[u8]) -> Result<(), AppError> {
        if y.len() != self.y_bytes || uv.len() != self.uv_bytes {
            return Err(AppError::validation(
                "NV12 planes do not match their declared dimensions",
            ));
        }
        Ok(())
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn y_bytes(&self) -> usize {
        self.y_bytes
    }
    pub fn uv_bytes(&self) -> usize {
        self.uv_bytes
    }

    pub fn frame_bytes(&self) -> usize {
        self.y_bytes + self.uv_bytes
    }
}

/// Reusable plane textures owned by a native render layer.
///
/// Dropping this value releases the wgpu handles after pending GPU work completes.
/// Uploading another frame reuses both textures; no per-frame GPU allocation is needed.
pub struct Nv12Textures {
    layout: Nv12Layout,
    pub y: wgpu::Texture,
    pub uv: wgpu::Texture,
    pub y_view: wgpu::TextureView,
    pub uv_view: wgpu::TextureView,
}

impl Nv12Textures {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Result<Self, AppError> {
        let layout = Nv12Layout::new(width, height)?;
        let max = device.limits().max_texture_dimension_2d;
        if width > max || height > max {
            return Err(AppError::validation(
                "NV12 dimensions exceed the GPU texture limit",
            ));
        }
        let make_plane = |label, width, height, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let y = make_plane("video NV12 Y", width, height, wgpu::TextureFormat::R8Unorm);
        let uv = make_plane(
            "video NV12 UV",
            width / 2,
            height / 2,
            wgpu::TextureFormat::Rg8Unorm,
        );
        let y_view = y.create_view(&Default::default());
        let uv_view = uv.create_view(&Default::default());
        Ok(Self {
            layout,
            y,
            uv,
            y_view,
            uv_view,
        })
    }

    pub fn layout(&self) -> Nv12Layout {
        self.layout
    }

    pub fn upload(&self, queue: &wgpu::Queue, y: &[u8], uv: &[u8]) -> Result<(), AppError> {
        self.layout.validate_planes(y, uv)?;
        for (texture, bytes, width, height) in [
            (&self.y, y, self.layout.width, self.layout.height),
            (&self.uv, uv, self.layout.width / 2, self.layout.height / 2),
        ] {
            // Both planes have width bytes per row: UV has two bytes per half-size texel.
            // Queue::write_texture accepts tightly packed rows without 256-byte padding.
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.layout.width),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_has_full_luma_and_half_size_chroma() -> Result<(), AppError> {
        let layout = Nv12Layout::new(1920, 1080)?;
        assert_eq!(layout.y_bytes, 2_073_600);
        assert_eq!(layout.uv_bytes, 1_036_800);
        assert_eq!(layout.frame_bytes(), 3_110_400);
        Ok(())
    }

    #[test]
    fn invalid_extents_and_truncated_planes_are_errors() -> Result<(), AppError> {
        for (width, height) in [(0, 2), (2, 0), (3, 2), (2, 3)] {
            assert!(Nv12Layout::new(width, height).is_err());
        }
        let layout = Nv12Layout::new(4, 2)?;
        assert!(layout.validate_planes(&[0; 8], &[128; 4]).is_ok());
        assert!(layout.validate_planes(&[0; 7], &[128; 4]).is_err());
        assert!(layout.validate_planes(&[0; 8], &[128; 3]).is_err());
        Ok(())
    }
}
