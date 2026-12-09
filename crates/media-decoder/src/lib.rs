//! Layer-owned image assets and bounded FFmpeg sidecar video decoding.
//!
//! Media bytes stay in native Rust/GPU memory. No frame data belongs in JSON IPC.

pub mod gpu;
pub mod image_cache;
pub mod video;

pub use gpu::{Nv12Layout, Nv12Textures, NV12_TO_LINEAR_WGSL};
pub use image_cache::{
    DecodedImage, ImageAssetManager, ImageCacheConfig, ImageCacheUsage, ImageSource, ImageStatus,
    ImageTexture,
};
pub use video::{
    ExportDecoder, FfmpegSidecar, FrameRate, Nv12Frame, Nv12FrameRing, PreviewDecoder, VideoInfo,
    VideoSource,
};
