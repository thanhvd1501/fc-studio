//! Reusable ping-pong texture pool for linear `Rgba16Float` intermediates.
//!
//! Every intermediate render target in the graph is allocated from this pool.
//! The pool hands out alternating textures so a pass can read the previous
//! result while writing the next one, which keeps the whole graph free of
//! per-frame GPU allocations.

use project_schema::AppError;

/// The linear working-space format used by every intermediate pass.
pub const INTERMEDIATE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The name of a pooled texture slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PoolSlot {
    /// Index of the texture inside its ping-pong pair.
    pub index: usize,
    /// Which side of the pair the texture belongs to.
    pub parity: Parity,
}

/// The side of a ping-pong pair a texture belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Parity {
    /// The texture that holds the previous result.
    Back,
    /// The texture that receives the next result.
    Front,
}

impl Parity {
    /// The opposite side of the pair.
    pub fn flip(self) -> Self {
        match self {
            Self::Back => Self::Front,
            Self::Front => Self::Back,
        }
    }
}

/// A single pooled render target.
pub struct PoolTexture {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub size: wgpu::Extent3d,
}

/// A ping-pong pair of linear render targets.
pub struct PingPongPair {
    pub back: PoolTexture,
    pub front: PoolTexture,
    /// The parity that currently holds the valid result.
    pub current: Parity,
}

impl PingPongPair {
    /// The texture holding the current result.
    pub fn source(&self) -> &PoolTexture {
        match self.current {
            Parity::Back => &self.back,
            Parity::Front => &self.front,
        }
    }

    /// The texture that receives the next result.
    pub fn target(&self) -> &PoolTexture {
        match self.current {
            Parity::Back => &self.front,
            Parity::Front => &self.back,
        }
    }

    /// Swap the pair so the freshly written texture becomes the source.
    pub fn swap(&mut self) {
        self.current = self.current.flip();
    }

    pub fn size(&self) -> wgpu::Extent3d {
        self.back.size
    }
}

/// A pool of reusable ping-pong render targets of one size.
///
/// The pool grows on demand and never shrinks during a session, so a steady
/// frame does not allocate GPU memory.
pub struct TexturePool {
    size: wgpu::Extent3d,
    pairs: Vec<PingPongPair>,
    format: wgpu::TextureFormat,
    label: String,
}

impl TexturePool {
    /// Create an empty pool for a given target size.
    pub fn new(width: u32, height: u32, format: wgpu::TextureFormat) -> Result<Self, AppError> {
        if width == 0 || height == 0 {
            return Err(AppError::validation(
                "texture pool size must be greater than zero",
            ));
        }
        Ok(Self {
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            pairs: Vec::new(),
            format,
            label: "render-pool".to_owned(),
        })
    }

    /// Create a pool that renders into the linear intermediate format.
    pub fn linear(width: u32, height: u32) -> Result<Self, AppError> {
        Self::new(width, height, INTERMEDIATE_FORMAT)
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn size(&self) -> wgpu::Extent3d {
        self.size
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn pair_count(&self) -> usize {
        self.pairs.len()
    }

    /// Borrow a ping-pong pair, growing the pool if needed.
    pub fn acquire(&mut self, device: &wgpu::Device) -> &mut PingPongPair {
        if self.pairs.is_empty() {
            self.pairs.push(self.create_pair(device));
        }
        // Pairs are recycled round-robin so the same slot is reused across
        // frames and the GPU can keep its memory resident.
        let index = self.pairs.len() - 1;
        let pair = &mut self.pairs[index];
        pair.current = Parity::Back;
        pair
    }

    /// Borrow a specific pair slot, growing the pool if needed.
    pub fn acquire_slot(&mut self, device: &wgpu::Device, slot: usize) -> &mut PingPongPair {
        while self.pairs.len() <= slot {
            self.pairs.push(self.create_pair(device));
        }
        let pair = &mut self.pairs[slot];
        pair.current = Parity::Back;
        pair
    }

    /// Borrow a pair for the duration of a closure without holding the pool
    /// borrow across the closure body.
    pub fn with_pair<R>(
        &mut self,
        device: &wgpu::Device,
        slot: usize,
        body: impl FnOnce(&mut PingPongPair) -> R,
    ) -> R {
        let pair = self.acquire_slot(device, slot);
        body(pair)
    }

    fn create_pair(&self, device: &wgpu::Device) -> PingPongPair {
        let back = self.create_texture(device, "back");
        let front = self.create_texture(device, "front");
        PingPongPair {
            back,
            front,
            current: Parity::Back,
        }
    }

    fn create_texture(&self, device: &wgpu::Device, parity: &str) -> PoolTexture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&format!("{}-{parity}", self.label)),
            size: self.size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        PoolTexture {
            texture,
            view,
            size: self.size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_rejects_zero_sized_targets() {
        assert!(TexturePool::linear(0, 100).is_err());
        assert!(TexturePool::linear(100, 0).is_err());
    }

    #[test]
    fn pool_defaults_to_the_linear_intermediate_format() {
        let pool = TexturePool::linear(1920, 1080).expect("pool");
        assert_eq!(pool.format(), wgpu::TextureFormat::Rgba16Float);
        assert_eq!(pool.size().width, 1920);
        assert_eq!(pool.size().height, 1080);
        assert_eq!(pool.pair_count(), 0);
    }

    #[test]
    fn parity_flipping_is_an_involution() {
        assert_eq!(Parity::Back.flip(), Parity::Front);
        assert_eq!(Parity::Front.flip(), Parity::Back);
        assert_eq!(Parity::Back.flip().flip(), Parity::Back);
    }

    #[test]
    fn pool_slot_ordering_is_stable() {
        let mut slots = vec![
            PoolSlot {
                index: 1,
                parity: Parity::Back,
            },
            PoolSlot {
                index: 0,
                parity: Parity::Front,
            },
        ];
        slots.sort();
        assert_eq!(slots[0].index, 0);
        assert_eq!(slots[0].parity, Parity::Front);
    }
}
