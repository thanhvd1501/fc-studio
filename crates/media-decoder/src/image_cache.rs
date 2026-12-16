//! Bounded asynchronous image loading and per-layer GPU texture ownership.
//!
//! Decoding and network I/O happen on one bounded background worker. GPU
//! objects are created lazily by `upload_layer` on the renderer's device/queue.

use std::{
    collections::HashMap,
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use project_schema::AppError;

/// Image and URL bodies are capped before they are decoded.
pub const DEFAULT_MAX_SOURCE_BYTES: u64 = 64 * 1024 * 1024;
/// Prevent decompression bombs and unreasonable GPU allocations.
pub const DEFAULT_MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;
/// A CPU cache budget; GPU allocations have their own independent budget.
pub const DEFAULT_MAX_CPU_CACHE_BYTES: u64 = 512 * 1024 * 1024;
pub const DEFAULT_MAX_GPU_CACHE_BYTES: u64 = 512 * 1024 * 1024;
const DEFAULT_WORK_QUEUE_CAPACITY: usize = 8;
const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct ImageCacheConfig {
    pub max_source_bytes: u64,
    pub max_image_pixels: u64,
    pub max_cpu_cache_bytes: u64,
    pub max_gpu_cache_bytes: u64,
    pub work_queue_capacity: usize,
    pub http_timeout: Duration,
}

impl Default for ImageCacheConfig {
    fn default() -> Self {
        Self {
            max_source_bytes: DEFAULT_MAX_SOURCE_BYTES,
            max_image_pixels: DEFAULT_MAX_IMAGE_PIXELS,
            max_cpu_cache_bytes: DEFAULT_MAX_CPU_CACHE_BYTES,
            max_gpu_cache_bytes: DEFAULT_MAX_GPU_CACHE_BYTES,
            work_queue_capacity: DEFAULT_WORK_QUEUE_CAPACITY,
            http_timeout: DEFAULT_HTTP_TIMEOUT,
        }
    }
}

/// An image's origin. URLs are normalized before they are used as cache keys.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageSource {
    File(PathBuf),
    Url(String),
}

pub const BUILTIN_SCENE_IMAGE_PREFIX: &str = "builtin-scene://";
// Share the exact, ordered allowlist with the desktop gallery. Never join
// arbitrary filenames from a project onto the application resource directory.
const SCENE_GALLERY: &str = include_str!("../../../assets/backgrounds/gallery.txt");

impl ImageSource {
    /// Turn a project scene image identifier into the same image source for
    /// native preview and video export. Do not persist the resolved file path.
    pub fn scene(path: &str) -> Result<Self, AppError> {
        if let Some(name) = path.strip_prefix(BUILTIN_SCENE_IMAGE_PREFIX) {
            if name.is_empty() || !SCENE_GALLERY.lines().any(|file| file == name) {
                return Err(AppError::validation("Unknown built-in scene image"));
            }
            let relative = Path::new("assets/backgrounds").join(name);
            let bundled = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|p| p.join(&relative)));
            let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(&relative);
            return bundled.into_iter().chain(std::iter::once(source))
                .find(|candidate| candidate.is_file())
                .map(Self::File)
                .ok_or_else(|| AppError::new("scene_image", format!("Missing built-in scene image: {name}")));
        }
        if path.starts_with("http://") || path.starts_with("https://") {
            Ok(Self::Url(path.into()))
        } else {
            Ok(Self::File(path.into()))
        }
    }

    fn normalized(self) -> Result<Self, AppError> {
        match self {
            Self::File(path) => {
                // Resolve lexically without touching the media file, a network
                // share or symlink target on the renderer/control thread.
                let full_path = std::path::absolute(&path).map_err(|error| {
                    AppError::new(
                        "image_io",
                        format!("Could not resolve image path {}: {error}", path.display()),
                    )
                })?;
                Ok(Self::File(full_path))
            }
            Self::Url(value) => {
                let mut url = reqwest::Url::parse(&value)
                    .map_err(|error| AppError::new("image_url", error.to_string()))?;
                if !matches!(url.scheme(), "http" | "https") {
                    return Err(AppError::new(
                        "image_url",
                        "Image URLs must use HTTP or HTTPS",
                    ));
                }
                if !url.username().is_empty() || url.password().is_some() {
                    return Err(AppError::new(
                        "image_url",
                        "Credentials in image URLs are not supported",
                    ));
                }
                url.set_fragment(None);
                Ok(Self::Url(url.to_string()))
            }
        }
    }
}

#[derive(Debug)]
pub struct DecodedImage {
    width: u32,
    height: u32,
    rgba8: Arc<[u8]>,
    _cache_accounting: Option<ByteReservation>,
}

impl DecodedImage {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Pixels are tightly packed, top-to-bottom, RGBA8 in sRGB space.
    pub fn rgba8(&self) -> &[u8] {
        &self.rgba8
    }

    pub fn byte_len(&self) -> usize {
        self.rgba8.len()
    }
}

/// GPU-owned RGBA texture. Clones share the WGPU allocation. The cache releases
/// its owner as soon as the last layer using the source is removed; outstanding
/// renderer handles keep the allocation alive until they are dropped.
/// Renderer users must retain `Arc<ImageTexture>` rather than cloning the inner
/// raw WGPU texture/view independently, so managed budget accounting follows the
/// full lifetime of each allocation.
pub struct ImageTexture {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
    estimated_bytes: u64,
    cache_accounting: Arc<AtomicU64>,
}

impl std::fmt::Debug for ImageTexture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageTexture")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("estimated_bytes", &self.estimated_bytes)
            .finish_non_exhaustive()
    }
}

impl ImageTexture {
    pub fn estimated_bytes(&self) -> u64 {
        self.estimated_bytes
    }
}

impl Drop for ImageTexture {
    fn drop(&mut self) {
        self.cache_accounting
            .fetch_sub(self.estimated_bytes, Ordering::AcqRel);
    }
}

#[derive(Debug)]
struct ByteReservation {
    counter: Arc<AtomicU64>,
    bytes: u64,
}

impl Drop for ByteReservation {
    fn drop(&mut self) {
        self.counter.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageStatus {
    Loading,
    Ready,
    Failed(AppError),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImageCacheUsage {
    /// Live decoded allocations, including bounded worker completions and
    /// renderer-held handles whose original layer has already been removed.
    pub cpu_bytes: u64,
    /// Live texture bytes, including renderer-held handles after layer removal.
    pub gpu_bytes: u64,
    pub sources: usize,
    pub layers: usize,
}

#[derive(Debug)]
enum AssetState {
    Loading(Arc<AtomicBool>),
    Ready(Arc<DecodedImage>),
    Failed(AppError),
}

#[derive(Debug)]
struct CacheEntry {
    state: AssetState,
    texture: Option<Arc<ImageTexture>>,
}

#[derive(Debug, Clone)]
struct LayerAsset {
    source: ImageSource,
}

struct DecodeJob {
    source: ImageSource,
    token: u64,
    cancel: Arc<AtomicBool>,
}

struct DecodeCompletion {
    source: ImageSource,
    token: u64,
    result: Result<DecodedImage, AppError>,
}

/// Owns async image jobs, shared decoded sources and one texture per source.
/// Call `poll` regularly on the renderer/control thread to install completions.
pub struct ImageAssetManager {
    config: ImageCacheConfig,
    work_tx: Option<SyncSender<DecodeJob>>,
    completion_rx: Receiver<DecodeCompletion>,
    worker: Option<JoinHandle<()>>,
    cache: HashMap<ImageSource, CacheEntry>,
    layers: HashMap<String, LayerAsset>,
    // Completion tokens live in this side map so a stale worker completion
    // cannot replace a retried generation of the same URL/source.
    active_tokens: HashMap<ImageSource, u64>,
    next_token: u64,
    cpu_cache_bytes: Arc<AtomicU64>,
    gpu_cache_bytes: Arc<AtomicU64>,
}

impl std::fmt::Debug for ImageAssetManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageAssetManager")
            .field("cache_entries", &self.cache.len())
            .field("layers", &self.layers.len())
            .field("cpu_cache_bytes", &self.cpu_cache_bytes)
            .field("gpu_cache_bytes", &self.gpu_cache_bytes)
            .finish_non_exhaustive()
    }
}

impl ImageAssetManager {
    pub fn new(config: ImageCacheConfig) -> Result<Self, AppError> {
        if config.max_source_bytes == 0
            || config.max_image_pixels == 0
            || config.max_cpu_cache_bytes == 0
            || config.max_gpu_cache_bytes == 0
            || config.work_queue_capacity == 0
            || config.http_timeout.is_zero()
        {
            return Err(AppError::validation(
                "Image cache limits, queue capacity and HTTP timeout must be non-zero",
            ));
        }
        let (work_tx, work_rx) = mpsc::sync_channel(config.work_queue_capacity);
        // At most one completed decoded image waits for the renderer. Blocking
        // here provides back pressure instead of accumulating pixel allocations.
        let (completion_tx, completion_rx) = mpsc::sync_channel(1);
        let worker_config = config.clone();
        let cpu_cache_bytes = Arc::new(AtomicU64::new(0));
        let worker_cpu_bytes = Arc::clone(&cpu_cache_bytes);
        let worker = thread::Builder::new()
            .name("image-asset-loader".to_owned())
            .spawn(move || image_worker(work_rx, completion_tx, worker_config, worker_cpu_bytes))
            .map_err(|error| AppError::new("image_worker", error.to_string()))?;
        Ok(Self {
            config,
            work_tx: Some(work_tx),
            completion_rx,
            worker: Some(worker),
            cache: HashMap::new(),
            layers: HashMap::new(),
            active_tokens: HashMap::new(),
            next_token: 1,
            cpu_cache_bytes,
            gpu_cache_bytes: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Schedule a local file or HTTP(S) URL for a layer. Identical normalized
    /// sources share downloads, decoded pixels and GPU texture allocations.
    /// Work is never performed on the calling thread; a full worker queue is an
    /// explicit error and leaves any previous layer assignment unchanged.
    pub fn request_layer(
        &mut self,
        layer_id: impl Into<String>,
        source: ImageSource,
    ) -> Result<(), AppError> {
        let layer_id = layer_id.into();
        if layer_id.trim().is_empty() {
            return Err(AppError::validation("Image layer ID cannot be empty"));
        }
        let source = source.normalized()?;
        if self
            .layers
            .get(&layer_id)
            .is_some_and(|layer| layer.source == source)
        {
            return Ok(());
        }

        if !self.cache.contains_key(&source) {
            let token = self.next_token;
            self.next_token = self.next_token.wrapping_add(1).max(1);
            let cancel = Arc::new(AtomicBool::new(false));
            let job = DecodeJob {
                source: source.clone(),
                token,
                cancel: Arc::clone(&cancel),
            };
            let tx = self
                .work_tx
                .as_ref()
                .ok_or_else(|| AppError::new("image_worker", "Image manager is shutting down"))?;
            tx.try_send(job).map_err(|error| match error {
                TrySendError::Full(_) => AppError::new(
                    "image_queue_full",
                    "Image worker queue is full; retry after pending assets complete",
                ),
                TrySendError::Disconnected(_) => {
                    AppError::new("image_worker", "Image worker has stopped")
                }
            })?;
            self.cache.insert(
                source.clone(),
                CacheEntry {
                    state: AssetState::Loading(cancel),
                    texture: None,
                },
            );
            self.active_tokens.insert(source.clone(), token);
        }

        let previous = self.layers.insert(
            layer_id,
            LayerAsset {
                source: source.clone(),
            },
        );
        if let Some(previous) = previous {
            self.release_source_if_unused(&previous.source);
        }
        Ok(())
    }

    /// Retry an asset whose most recent decode/download failed.
    pub fn retry_layer(&mut self, layer_id: &str) -> Result<(), AppError> {
        let source = self
            .layers
            .get(layer_id)
            .map(|layer| layer.source.clone())
            .ok_or_else(|| AppError::validation("Cannot retry an unknown image layer"))?;
        if !matches!(
            self.cache.get(&source).map(|entry| &entry.state),
            Some(AssetState::Failed(_))
        ) {
            return Ok(());
        }
        self.schedule_retry(source)
    }

    fn schedule_retry(&mut self, source: ImageSource) -> Result<(), AppError> {
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1).max(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let job = DecodeJob {
            source: source.clone(),
            token,
            cancel: Arc::clone(&cancel),
        };
        let tx = self
            .work_tx
            .as_ref()
            .ok_or_else(|| AppError::new("image_worker", "Image manager is shutting down"))?;
        tx.try_send(job).map_err(|error| match error {
            TrySendError::Full(_) => AppError::new(
                "image_queue_full",
                "Image worker queue is full; retry after pending assets complete",
            ),
            TrySendError::Disconnected(_) => {
                AppError::new("image_worker", "Image worker has stopped")
            }
        })?;
        self.cache.insert(
            source.clone(),
            CacheEntry {
                state: AssetState::Loading(cancel),
                texture: None,
            },
        );
        self.active_tokens.insert(source, token);
        Ok(())
    }

    /// Install finished decode results and return the number processed.
    pub fn poll(&mut self) -> usize {
        let mut processed = 0;
        while let Ok(completion) = self.completion_rx.try_recv() {
            processed += 1;
            let current_token = self.active_tokens.get(&completion.source).copied();
            let source_in_use = self.source_is_in_use(&completion.source);
            let Some(entry) = self.cache.get_mut(&completion.source) else {
                continue;
            };
            if current_token != Some(completion.token) || !source_in_use {
                continue;
            }
            match completion.result {
                Ok(image) => entry.state = AssetState::Ready(Arc::new(image)),
                Err(error) => entry.state = AssetState::Failed(error),
            }
        }
        processed
    }

    /// Read the status of the source assigned to a layer.
    pub fn status(&self, layer_id: &str) -> Option<ImageStatus> {
        let source = &self.layers.get(layer_id)?.source;
        Some(match &self.cache.get(source)?.state {
            AssetState::Loading(_) => ImageStatus::Loading,
            AssetState::Ready(_) => ImageStatus::Ready,
            AssetState::Failed(error) => ImageStatus::Failed(error.clone()),
        })
    }

    /// Return decoded pixels when they are ready.
    pub fn image_for_layer(&self, layer_id: &str) -> Option<Arc<DecodedImage>> {
        let source = &self.layers.get(layer_id)?.source;
        match &self.cache.get(source)?.state {
            AssetState::Ready(image) => Some(Arc::clone(image)),
            _ => None,
        }
    }

    /// Lazily upload a layer's decoded pixels as an sRGB texture. This must be
    /// called from a thread with access to the renderer's WGPU device and queue.
    pub fn upload_layer(
        &mut self,
        layer_id: &str,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Option<Arc<ImageTexture>>, AppError> {
        let source = match self.layers.get(layer_id) {
            Some(layer) => layer.source.clone(),
            None => return Ok(None),
        };
        let entry = match self.cache.get_mut(&source) {
            Some(entry) => entry,
            None => return Ok(None),
        };
        if let Some(texture) = &entry.texture {
            return Ok(Some(Arc::clone(texture)));
        }
        let image = match &entry.state {
            AssetState::Ready(image) => Arc::clone(image),
            _ => return Ok(None),
        };
        if image.width > device.limits().max_texture_dimension_2d
            || image.height > device.limits().max_texture_dimension_2d
            || image.width.checked_mul(4).is_none()
        {
            return Err(AppError::new(
                "image_dimensions",
                "Decoded image exceeds this GPU device's texture dimensions",
            ));
        }
        let estimated_bytes = image.byte_len() as u64;
        if !reserve_bytes(
            &self.gpu_cache_bytes,
            self.config.max_gpu_cache_bytes,
            estimated_bytes,
        ) {
            return Err(AppError::new(
                "image_cache_full",
                "GPU texture would exceed the image texture-cache budget",
            ));
        }
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("media-decoder-image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image.rgba8,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * 4),
                rows_per_image: Some(image.height),
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let texture = Arc::new(ImageTexture {
            texture,
            view,
            width: image.width,
            height: image.height,
            estimated_bytes,
            cache_accounting: Arc::clone(&self.gpu_cache_bytes),
        });
        let entry = self.cache.get_mut(&source).ok_or_else(|| {
            AppError::new(
                "image_cache",
                "Image layer was removed during texture upload",
            )
        })?;
        entry.texture = Some(Arc::clone(&texture));
        Ok(Some(texture))
    }

    /// Remove a layer and immediately release the manager's CPU/GPU cache
    /// owners if it was the last layer referencing that source.
    pub fn remove_layer(&mut self, layer_id: &str) -> bool {
        let Some(layer) = self.layers.remove(layer_id) else {
            return false;
        };
        self.release_source_if_unused(&layer.source);
        true
    }

    pub fn clear(&mut self) {
        self.layers.clear();
        for (_, entry) in self.cache.drain() {
            if let AssetState::Loading(cancel) = entry.state {
                cancel.store(true, Ordering::Release);
            }
        }
        self.active_tokens.clear();
    }

    pub fn usage(&self) -> ImageCacheUsage {
        ImageCacheUsage {
            cpu_bytes: self.cpu_cache_bytes.load(Ordering::Acquire),
            gpu_bytes: self.gpu_cache_bytes.load(Ordering::Acquire),
            sources: self.cache.len(),
            layers: self.layers.len(),
        }
    }

    fn release_source_if_unused(&mut self, source: &ImageSource) {
        if self.source_is_in_use(source) {
            return;
        }
        self.active_tokens.remove(source);
        if let Some(entry) = self.cache.remove(source) {
            match entry.state {
                AssetState::Loading(cancel) => cancel.store(true, Ordering::Release),
                AssetState::Ready(_) => {}
                AssetState::Failed(_) => {}
            }
            drop(entry.texture);
        }
    }

    fn source_is_in_use(&self, source: &ImageSource) -> bool {
        self.layers.values().any(|layer| &layer.source == source)
    }
}

impl Drop for ImageAssetManager {
    fn drop(&mut self) {
        self.clear();
        self.work_tx.take();
        // Unblock a worker waiting to publish its bounded completion before
        // joining it. It may still finish a bounded HTTP read/timeout.
        let (_, empty_rx) = mpsc::channel();
        let old_rx = std::mem::replace(&mut self.completion_rx, empty_rx);
        drop(old_rx);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn image_worker(
    work_rx: Receiver<DecodeJob>,
    completion_tx: SyncSender<DecodeCompletion>,
    config: ImageCacheConfig,
    cpu_cache_bytes: Arc<AtomicU64>,
) {
    while let Ok(job) = work_rx.recv() {
        let result = if job.cancel.load(Ordering::Acquire) {
            Err(AppError::new(
                "image_cancelled",
                "Image request was cancelled",
            ))
        } else {
            decode_source(&job.source, &config, &job.cancel, &cpu_cache_bytes)
        };
        if !job.cancel.load(Ordering::Acquire) {
            let _ = completion_tx.send(DecodeCompletion {
                source: job.source,
                token: job.token,
                result,
            });
        }
    }
}

fn decode_source(
    source: &ImageSource,
    config: &ImageCacheConfig,
    cancel: &AtomicBool,
    cpu_cache_bytes: &Arc<AtomicU64>,
) -> Result<DecodedImage, AppError> {
    let bytes = match source {
        ImageSource::File(path) => read_limited_file(path, config.max_source_bytes, cancel)?,
        ImageSource::Url(url) => download_limited(url, config, cancel)?,
    };
    if cancel.load(Ordering::Acquire) {
        return Err(AppError::new(
            "image_cancelled",
            "Image request was cancelled",
        ));
    }
    decode_image(
        &bytes,
        config.max_image_pixels,
        Some((cpu_cache_bytes, config.max_cpu_cache_bytes)),
    )
}

fn read_limited_file(
    path: &Path,
    max_bytes: u64,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, AppError> {
    let file = File::open(path).map_err(|error| {
        AppError::new(
            "image_io",
            format!("Could not open {}: {error}", path.display()),
        )
    })?;
    if file
        .metadata()
        .map_err(|error| AppError::new("image_io", error.to_string()))?
        .len()
        > max_bytes
    {
        return Err(AppError::new(
            "image_too_large",
            "Image file exceeds the source byte limit",
        ));
    }
    read_limited(file, max_bytes, cancel)
}

fn download_limited(
    url: &str,
    config: &ImageCacheConfig,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, AppError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(config.http_timeout)
        .user_agent("fc-studio-media-decoder/0.1")
        .redirect(reqwest::redirect::Policy::limited(8))
        .build()
        .map_err(|error| AppError::new("image_http", error.to_string()))?;
    let response = client
        .get(url)
        .send()
        .map_err(|error| AppError::new("image_http", error.to_string()))?;
    if !response.status().is_success() {
        return Err(AppError::new(
            "image_http",
            format!("Image URL returned HTTP status {}", response.status()),
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > config.max_source_bytes)
    {
        return Err(AppError::new(
            "image_too_large",
            "Image download exceeds the source byte limit",
        ));
    }
    read_limited(response, config.max_source_bytes, cancel)
}

fn read_limited(
    mut reader: impl Read,
    max_bytes: u64,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(AppError::new(
                "image_cancelled",
                "Image request was cancelled",
            ));
        }
        let count = reader
            .read(&mut chunk)
            .map_err(|error| AppError::new("image_io", error.to_string()))?;
        if count == 0 {
            return Ok(bytes);
        }
        if bytes.len() as u64 + count as u64 > max_bytes {
            return Err(AppError::new(
                "image_too_large",
                "Image source exceeds the byte limit",
            ));
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
}

fn decode_image(
    bytes: &[u8],
    max_pixels: u64,
    budget: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<DecodedImage, AppError> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| AppError::new("image_decode", error.to_string()))?;
    let format = reader
        .format()
        .ok_or_else(|| AppError::new("image_format", "Image format could not be identified"))?;
    if !matches!(
        format,
        image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
    ) {
        return Err(AppError::new(
            "image_format",
            "Only PNG, JPEG and WebP images are supported",
        ));
    }
    let (width, height) = reader
        .into_dimensions()
        .map_err(|error| AppError::new("image_decode", error.to_string()))?;
    let pixel_count = u64::from(width).saturating_mul(u64::from(height));
    if width == 0 || height == 0 || pixel_count > max_pixels {
        return Err(AppError::new(
            "image_dimensions",
            format!("Image dimensions {width}x{height} exceed the configured pixel limit"),
        ));
    }
    let byte_count = pixel_count
        .checked_mul(4)
        .ok_or_else(|| AppError::new("image_dimensions", "Decoded image byte count overflows"))?;
    // Reserve before the full pixel decoder runs. Dropping this local guard on
    // any decoding error also releases the reservation automatically.
    let cache_accounting = if let Some((counter, limit)) = budget {
        if !reserve_bytes(counter, limit, byte_count) {
            return Err(AppError::new(
                "image_cache_full",
                "Decoded image would exceed the CPU image-cache budget",
            ));
        }
        Some(ByteReservation {
            counter: Arc::clone(counter),
            bytes: byte_count,
        })
    } else {
        None
    };
    let decoded = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| AppError::new("image_decode", error.to_string()))?
        .decode()
        .map_err(|error| AppError::new("image_decode", error.to_string()))?
        .into_rgba8();
    if decoded.width() != width || decoded.height() != height {
        return Err(AppError::new(
            "image_decode",
            "Decoded dimensions changed unexpectedly",
        ));
    }
    Ok(DecodedImage {
        width,
        height,
        rgba8: Arc::from(decoded.into_raw()),
        _cache_accounting: cache_accounting,
    })
}

fn reserve_bytes(counter: &AtomicU64, limit: u64, amount: u64) -> bool {
    let mut current = counter.load(Ordering::Acquire);
    loop {
        let Some(next) = current.checked_add(amount) else {
            return false;
        };
        if next > limit {
            return false;
        }
        match counter.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::TcpListener,
        sync::Weak,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("fc-image-cache-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temporary fixture directory");
        path
    }

    fn encoded(format: image::ImageFormat) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(7, 5, |x, y| {
            image::Rgba([x as u8 * 20, y as u8 * 30, 90, 255])
        });
        let mut cursor = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut cursor, format)
            .expect("encode image fixture");
        cursor.into_inner()
    }

    fn wait_ready(manager: &mut ImageAssetManager, layer: &str) {
        for _ in 0..500 {
            manager.poll();
            if matches!(
                manager.status(layer),
                Some(ImageStatus::Ready | ImageStatus::Failed(_))
            ) {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("image decode did not complete");
    }

    #[test]
    fn built_in_gallery_resolves_only_listed_and_decodable_images() -> Result<(), AppError> {
        let mut seen = std::collections::HashSet::new();
        for name in SCENE_GALLERY.lines() {
            assert!(seen.insert(name), "duplicate gallery entry: {name}");
            assert!(name.ends_with(".webp") && !name.contains(['/', '\\']));
            let source = ImageSource::scene(&format!("{BUILTIN_SCENE_IMAGE_PREFIX}{name}"))?;
            let image = decode_source(
                &source,
                &ImageCacheConfig::default(),
                &AtomicBool::new(false),
                &Arc::new(AtomicU64::new(0)),
            )?;
            assert!(image.width() > image.height() && image.height() > 0);
        }
        assert!(seen.len() >= 13);
        for name in ["", "../aurora-lake.webp", "not-listed.webp"] {
            assert!(ImageSource::scene(&format!("{BUILTIN_SCENE_IMAGE_PREFIX}{name}")).is_err());
        }
        Ok(())
    }

    #[test]
    fn asynchronously_decodes_png_jpeg_and_webp_to_rgba8() {
        let directory = temp_dir();
        let mut manager = ImageAssetManager::new(ImageCacheConfig::default()).expect("manager");
        for (name, format) in [
            ("image.png", image::ImageFormat::Png),
            ("image.jpg", image::ImageFormat::Jpeg),
            ("image.webp", image::ImageFormat::WebP),
        ] {
            let path = directory.join(name);
            std::fs::write(&path, encoded(format)).expect("write fixture");
            manager
                .request_layer(name, ImageSource::File(path))
                .expect("schedule image");
            wait_ready(&mut manager, name);
            let image = manager.image_for_layer(name).expect("decoded image");
            assert_eq!((image.width(), image.height()), (7, 5));
            assert_eq!(image.rgba8().len(), 7 * 5 * 4);
        }
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[test]
    fn shared_source_cache_releases_cpu_bytes_after_last_layer_removal() {
        let directory = temp_dir();
        let path = directory.join("shared.png");
        std::fs::write(&path, encoded(image::ImageFormat::Png)).expect("write fixture");
        let mut manager = ImageAssetManager::new(ImageCacheConfig::default()).expect("manager");
        manager
            .request_layer("background", ImageSource::File(path.clone()))
            .expect("request first layer");
        manager
            .request_layer("logo", ImageSource::File(path))
            .expect("request shared layer");
        wait_ready(&mut manager, "background");
        let image = manager.image_for_layer("background").expect("cached image");
        let weak: Weak<DecodedImage> = Arc::downgrade(&image);
        let same_image = manager
            .image_for_layer("logo")
            .expect("shared decoded image");
        assert!(Arc::ptr_eq(&image, &same_image));
        assert_eq!(manager.usage().cpu_bytes, (7 * 5 * 4) as u64);
        drop(image);
        drop(same_image);
        manager.remove_layer("background");
        assert!(weak.upgrade().is_some());
        assert_eq!(manager.usage().cpu_bytes, (7 * 5 * 4) as u64);
        manager.remove_layer("logo");
        assert_eq!(manager.usage().cpu_bytes, 0);
        assert_eq!(manager.usage().sources, 0);
        assert!(weak.upgrade().is_none());
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[test]
    fn url_download_is_async_and_cache_key_ignores_fragment() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind HTTP fixture");
        let address = listener.local_addr().expect("fixture address");
        let bytes = encoded(image::ImageFormat::Png);
        let server = thread::spawn(move || {
            for _ in 0..1 {
                let (mut stream, _) = listener.accept().expect("HTTP request");
                let mut request = [0u8; 2048];
                let _ = stream.read(&mut request).expect("read request");
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                )
                .expect("HTTP headers");
                stream.write_all(&bytes).expect("HTTP body");
            }
        });
        let mut manager = ImageAssetManager::new(ImageCacheConfig::default()).expect("manager");
        let url = format!("http://{address}/asset.png#first");
        manager
            .request_layer("remote", ImageSource::Url(url))
            .expect("request URL");
        manager
            .request_layer(
                "remote-copy",
                ImageSource::Url(format!("http://{address}/asset.png#second")),
            )
            .expect("request same normalized URL");
        wait_ready(&mut manager, "remote");
        assert!(manager.image_for_layer("remote-copy").is_some());
        server.join().expect("HTTP fixture thread");
    }

    #[test]
    fn failed_decode_is_reported_and_retry_can_recover() {
        let directory = temp_dir();
        let path = directory.join("bad.png");
        std::fs::write(&path, b"not an image").expect("write invalid fixture");
        let mut manager = ImageAssetManager::new(ImageCacheConfig::default()).expect("manager");
        manager
            .request_layer("layer", ImageSource::File(path.clone()))
            .expect("request image");
        wait_ready(&mut manager, "layer");
        assert!(matches!(
            manager.status("layer"),
            Some(ImageStatus::Failed(_))
        ));
        std::fs::write(&path, encoded(image::ImageFormat::Png)).expect("replace fixture");
        manager.retry_layer("layer").expect("retry failed image");
        wait_ready(&mut manager, "layer");
        assert_eq!(manager.status("layer"), Some(ImageStatus::Ready));
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[test]
    fn removed_inflight_generation_cannot_reinsert_or_replace_new_request() {
        let directory = temp_dir();
        let path = directory.join("changing.png");
        std::fs::write(&path, encoded(image::ImageFormat::Png)).expect("write fixture");
        let mut manager = ImageAssetManager::new(ImageCacheConfig::default()).expect("manager");
        manager
            .request_layer("layer", ImageSource::File(path.clone()))
            .expect("first generation");
        assert!(manager.remove_layer("layer"));
        manager
            .request_layer("layer", ImageSource::File(path))
            .expect("replacement generation");
        wait_ready(&mut manager, "layer");
        assert_eq!(manager.status("layer"), Some(ImageStatus::Ready));
        assert_eq!(manager.usage().sources, 1);
        assert_eq!(manager.usage().layers, 1);
        manager.remove_layer("layer");
        manager.poll();
        assert_eq!(manager.usage().sources, 0);
        assert_eq!(manager.usage().cpu_bytes, 0);
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[test]
    fn retained_image_handles_count_toward_budget_until_final_drop() {
        let directory = temp_dir();
        let first = directory.join("first.png");
        let second = directory.join("second.png");
        std::fs::write(&first, encoded(image::ImageFormat::Png)).expect("write first fixture");
        std::fs::write(&second, encoded(image::ImageFormat::Png)).expect("write second fixture");
        let config = ImageCacheConfig {
            max_cpu_cache_bytes: 7 * 5 * 4,
            ..ImageCacheConfig::default()
        };
        let mut manager = ImageAssetManager::new(config).expect("manager");
        manager
            .request_layer("first", ImageSource::File(first))
            .expect("first request");
        wait_ready(&mut manager, "first");
        let retained = manager.image_for_layer("first").expect("retained image");
        manager.remove_layer("first");
        assert_eq!(manager.usage().sources, 0);
        assert_eq!(manager.usage().cpu_bytes, 7 * 5 * 4);
        manager
            .request_layer("second", ImageSource::File(second))
            .expect("second request");
        wait_ready(&mut manager, "second");
        assert!(
            matches!(manager.status("second"), Some(ImageStatus::Failed(AppError { code, .. })) if code == "image_cache_full")
        );
        drop(retained);
        assert_eq!(manager.usage().cpu_bytes, 0);
        manager.retry_layer("second").expect("retry after release");
        wait_ready(&mut manager, "second");
        assert_eq!(manager.status("second"), Some(ImageStatus::Ready));
        manager.clear();
        assert_eq!(manager.usage().cpu_bytes, 0);
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[test]
    fn dimension_and_source_limits_reject_before_large_allocations() {
        let fixture = encoded(image::ImageFormat::Png);
        let error = decode_image(&fixture, 34, None).expect_err("35 pixels exceeds limit");
        assert_eq!(error.code, "image_dimensions");
        let cancel = AtomicBool::new(false);
        assert_eq!(
            read_limited(Cursor::new(fixture), 5, &cancel)
                .expect_err("body byte limit")
                .code,
            "image_too_large"
        );
    }

    #[test]
    fn clear_cancels_queued_and_completed_results_without_retained_bytes() {
        let directory = temp_dir();
        let mut manager = ImageAssetManager::new(ImageCacheConfig::default()).expect("manager");
        for index in 0..4 {
            let path = directory.join(format!("{index}.png"));
            std::fs::write(&path, encoded(image::ImageFormat::Png)).expect("write fixture");
            manager
                .request_layer(index.to_string(), ImageSource::File(path))
                .expect("queue request");
        }
        manager.clear();
        for _ in 0..10 {
            manager.poll();
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(manager.usage(), ImageCacheUsage::default());
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "requires a Windows DX12 hardware adapter; run explicitly on target hardware"]
    fn dx12_texture_cache_releases_last_owner_and_tracks_retained_handles() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
        }))
        .expect("DX12 hardware adapter required");
        assert_eq!(adapter.get_info().backend, wgpu::Backend::Dx12);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .expect("DX12 device");
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let directory = temp_dir();
        let path = directory.join("texture.png");
        std::fs::write(&path, encoded(image::ImageFormat::Png)).expect("write fixture");
        let mut manager = ImageAssetManager::new(ImageCacheConfig::default()).expect("manager");
        manager
            .request_layer("background", ImageSource::File(path.clone()))
            .expect("first layer");
        manager
            .request_layer("logo", ImageSource::File(path))
            .expect("shared layer");
        wait_ready(&mut manager, "background");
        let first = manager
            .upload_layer("background", &device, &queue)
            .expect("upload image")
            .expect("texture");
        let second = manager
            .upload_layer("logo", &device, &queue)
            .expect("upload shared image")
            .expect("shared texture");
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.texture.format(), wgpu::TextureFormat::Rgba8UnormSrgb);
        assert_eq!(manager.usage().gpu_bytes, 7 * 5 * 4);
        let weak = Arc::downgrade(&first);
        drop(second);
        manager.remove_layer("background");
        assert!(weak.upgrade().is_some());
        manager.remove_layer("logo");
        assert_eq!(manager.usage().sources, 0);
        assert_eq!(manager.usage().gpu_bytes, 7 * 5 * 4);
        assert!(weak.upgrade().is_some());
        drop(first);
        assert!(weak.upgrade().is_none());
        assert_eq!(manager.usage().gpu_bytes, 0);
        device.poll(wgpu::Maintain::Wait);
        assert!(pollster::block_on(device.pop_error_scope()).is_none());
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[test]
    fn limits_are_validated_and_unsupported_schemes_rejected() {
        let config = ImageCacheConfig {
            work_queue_capacity: 0,
            ..ImageCacheConfig::default()
        };
        assert!(ImageAssetManager::new(config).is_err());
        assert!(ImageSource::Url("file:///etc/passwd".to_owned())
            .normalized()
            .is_err());
        assert!(
            ImageSource::Url("https://user:pass@example.com/image.png".to_owned())
                .normalized()
                .is_err()
        );
    }
}
