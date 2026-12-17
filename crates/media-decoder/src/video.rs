//! Bounded NV12 decoding through the FFmpeg command-line sidecar.
//!
//! No FFmpeg C bindings are used. Export decoding is pull-based and sequential;
//! the caller may request an arbitrary index, in which case decoding restarts
//! from the beginning to preserve the exact CFR timestamp contract.

use project_schema::AppError;
use serde_json::Value;
use std::collections::VecDeque;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use url::Url;

const RING_CAPACITY: usize = 4;
const STDERR_LIMIT: usize = 8 * 1024;
const MAX_FRAME_BYTES: usize = 256 * 1024 * 1024;

/// A positive rational frame rate. Keeping the fraction avoids accumulating
/// floating-point drift over long exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRate {
    pub numerator: u32,
    pub denominator: u32,
}

impl FrameRate {
    pub fn new(numerator: u32, denominator: u32) -> Result<Self, AppError> {
        if numerator == 0 || denominator == 0 {
            return Err(AppError::validation(
                "frame rate numerator and denominator must be positive",
            ));
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    fn ffmpeg_value(self) -> String {
        format!("{}/{}", self.numerator, self.denominator)
    }

    /// Number of frames in a duration using the export contract: floor(duration × fps).
    pub fn frame_count(self, duration_ms: u64) -> Result<u64, AppError> {
        Self::new(self.numerator, self.denominator)?;
        let scaled = u128::from(duration_ms)
            .checked_mul(u128::from(self.numerator))
            .ok_or_else(|| AppError::validation("video frame count overflow"))?;
        let divisor = 1_000u128 * u128::from(self.denominator);
        u64::try_from(scaled / divisor)
            .map_err(|_| AppError::validation("video frame count exceeds addressable range"))
    }

    /// Both scene passes sample the same decoded CFR stream at the exact
    /// composition timestamp. Never advance by an estimated playback delta.
    pub fn loop_sample(self, time_ms: f64) -> u64 {
        let n = time_ms * f64::from(self.numerator) / (1000.0 * f64::from(self.denominator));
        (n + 1e-8).floor() as u64
    }

    /// Nearest CFR frame for a playhead position (ties round upward).
    pub fn frame_at_ms(self, playhead_ms: u64) -> Result<u64, AppError> {
        Self::new(self.numerator, self.denominator)?;
        let scaled = u128::from(playhead_ms)
            .checked_mul(u128::from(self.numerator))
            .ok_or_else(|| AppError::validation("video playhead overflow"))?;
        let divisor = 1_000u128 * u128::from(self.denominator);
        let rounded = (scaled + divisor / 2) / divisor;
        u64::try_from(rounded)
            .map_err(|_| AppError::validation("video frame index exceeds addressable range"))
    }
}

/// Accepted input sources. URL inputs deliberately permit only HTTP(S); this
/// prevents FFmpeg protocol strings from exposing arbitrary local resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoSource {
    File(PathBuf),
    Url(Url),
}

pub const BUILTIN_LOOP_PREFIX: &str = "builtin-loop://";
const LOOP_GALLERY: &str = include_str!("../../../assets/loops/gallery.json");

impl VideoSource {
    /// Resolve only registered identifiers, never paths supplied after the URI scheme.
    pub fn scene(path: &str) -> Result<Self, AppError> {
        if let Some(name) = path.strip_prefix(BUILTIN_LOOP_PREFIX) {
            let catalog: Vec<Value> = serde_json::from_str(LOOP_GALLERY)
                .map_err(|e| AppError::new("loop_gallery", e.to_string()))?;
            let allowed = name.strip_suffix(".mp4").is_some_and(|id| {
                !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && catalog.iter().any(|entry| entry["id"].as_str() == Some(id))
            });
            if !allowed {
                return Err(AppError::validation("Unknown built-in video loop"));
            }
            let relative = Path::new("assets/loops").join(name);
            let bundled = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join(&relative)));
            let source = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(&relative);
            return bundled
                .into_iter()
                .chain([source])
                .find(|p| p.is_file())
                .ok_or_else(|| {
                    AppError::new("loop_missing", format!("Missing built-in video: {name}"))
                })
                .and_then(Self::file);
        }
        if path.starts_with("https://") || path.starts_with("http://") {
            Self::url(path)
        } else {
            Self::file(path)
        }
    }

    fn validate(&self) -> Result<(), AppError> {
        match self {
            Self::File(path) => {
                if !path.is_file() {
                    return Err(AppError::validation(
                        "video input must be an existing local file",
                    ));
                }
                Ok(())
            }
            Self::Url(url) => Self::url(url.as_str()).map(|_| ()),
        }
    }

    fn protocols(&self) -> &'static str {
        match self {
            Self::File(_) => "file,http,https,tcp,tls,crypto",
            Self::Url(_) => "http,https,tcp,tls,crypto",
        }
    }

    pub fn file(path: impl Into<PathBuf>) -> Result<Self, AppError> {
        let path = path.into();
        if !path.is_file() {
            return Err(AppError::validation(format!(
                "video file does not exist: {}",
                path.display()
            )));
        }
        let canonical = fs::canonicalize(&path).map_err(|error| {
            AppError::new(
                "video_source",
                format!("cannot resolve video file: {error}"),
            )
        })?;
        Ok(Self::File(canonical))
    }

    pub fn url(value: &str) -> Result<Self, AppError> {
        let parsed = Url::parse(value)
            .map_err(|error| AppError::validation(format!("invalid video URL: {error}")))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(AppError::validation(
                "video URL must use http or https and include a host",
            ));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(AppError::validation(
                "credentials in video URLs are not allowed",
            ));
        }
        Ok(Self::Url(parsed))
    }

    fn argument(&self) -> String {
        match self {
            Self::File(path) => path.to_string_lossy().into_owned(),
            Self::Url(url) => url.as_str().to_owned(),
        }
    }
}

/// Location and dimensions of the first video stream reported by ffprobe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub source_frame_rate: FrameRate,
    /// Only present when stream metadata proves an integral, CFR clip period.
    pub loop_period: Option<u64>,
}

/// CPU staging representation for the renderer's R8Unorm Y and Rg8Unorm UV
/// textures. The UV plane is interleaved and subsampled 2×2 (4:2:0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nv12Frame {
    pub width: u32,
    pub height: u32,
    pub frame_index: u64,
    pub y: Vec<u8>,
    pub uv: Vec<u8>,
}

impl Nv12Frame {
    fn from_bytes(
        width: u32,
        height: u32,
        frame_index: u64,
        mut bytes: Vec<u8>,
    ) -> Result<Self, AppError> {
        let y_len = plane_y_len(width, height)?;
        let uv_len = plane_uv_len(width, height)?;
        if bytes.len() != y_len + uv_len {
            return Err(AppError::new(
                "video_frame",
                format!(
                    "FFmpeg returned {} bytes; expected {}",
                    bytes.len(),
                    y_len + uv_len
                ),
            ));
        }
        let uv = bytes.split_off(y_len);
        Ok(Self {
            width,
            height,
            frame_index,
            y: bytes,
            uv,
        })
    }

    fn read_planes(&mut self, reader: &mut impl Read) -> std::io::Result<()> {
        reader.read_exact(&mut self.y)?;
        reader.read_exact(&mut self.uv)
    }

    pub fn byte_len(&self) -> usize {
        self.y.len().saturating_add(self.uv.len())
    }
}

fn plane_y_len(width: u32, height: u32) -> Result<usize, AppError> {
    let y = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)));
    y.ok_or_else(|| AppError::validation("video frame dimensions overflow"))
}

fn plane_uv_len(width: u32, height: u32) -> Result<usize, AppError> {
    if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(AppError::validation(
            "NV12 requires even frame width and height",
        ));
    }
    plane_y_len(width, height).map(|len| len / 2)
}

fn frame_byte_len(width: u32, height: u32) -> Result<usize, AppError> {
    let y = plane_y_len(width, height)?;
    let uv = plane_uv_len(width, height)?;
    let total = y
        .checked_add(uv)
        .ok_or_else(|| AppError::validation("NV12 frame size overflow"))?;
    if width == 0 || height == 0 || total > MAX_FRAME_BYTES {
        return Err(AppError::validation(
            "NV12 frame dimensions exceed the 256 MiB staging limit",
        ));
    }
    Ok(total)
}

/// A fixed-capacity FIFO; pushing a fifth frame evicts the oldest frame.
#[derive(Debug, Default)]
pub struct Nv12FrameRing {
    frames: VecDeque<Arc<Nv12Frame>>,
}

impl Nv12FrameRing {
    pub fn new() -> Self {
        Self {
            frames: VecDeque::with_capacity(RING_CAPACITY),
        }
    }
    pub fn capacity(&self) -> usize {
        RING_CAPACITY
    }
    pub fn len(&self) -> usize {
        self.frames.len()
    }
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
    pub fn clear(&mut self) {
        self.frames.clear();
    }

    pub fn push(&mut self, frame: Nv12Frame) {
        if self.frames.len() == RING_CAPACITY {
            self.frames.pop_front();
        }
        self.frames.push_back(Arc::new(frame));
    }

    pub fn get(&self, frame_index: u64) -> Option<&Nv12Frame> {
        self.shared_frame(frame_index).map(Arc::as_ref)
    }

    fn shared_frame(&self, frame_index: u64) -> Option<&Arc<Nv12Frame>> {
        self.frames
            .iter()
            .find(|frame| frame.frame_index == frame_index)
    }

    pub fn newest(&self) -> Option<&Nv12Frame> {
        self.frames.back().map(Arc::as_ref)
    }
}

/// Resolved FFmpeg CLI sidecars. `discover` checks the explicit environment
/// override, the application directory, common bundle sidecar directories,
/// and finally PATH. `ffprobe` must be adjacent to the selected ffmpeg binary.
#[derive(Debug, Clone)]
pub struct FfmpegSidecar {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

impl FfmpegSidecar {
    pub fn with_path(ffmpeg: impl Into<PathBuf>) -> Result<Self, AppError> {
        let ffmpeg = ffmpeg.into();
        if !ffmpeg.is_file() {
            return Err(AppError::validation(format!(
                "ffmpeg sidecar not found: {}",
                ffmpeg.display()
            )));
        }
        let ffprobe_name = if ffmpeg
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("ffmpeg.exe"))
        {
            "ffprobe.exe"
        } else if ffmpeg
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("ffmpeg"))
        {
            "ffprobe"
        } else {
            return Err(AppError::validation(
                "sidecar binary must be named ffmpeg or ffmpeg.exe",
            ));
        };
        let ffprobe = ffmpeg
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(ffprobe_name);
        if !ffprobe.is_file() {
            return Err(AppError::validation(format!(
                "ffprobe companion is required beside {}",
                ffmpeg.display()
            )));
        }
        Ok(Self { ffmpeg, ffprobe })
    }

    pub fn discover() -> Result<Self, AppError> {
        if let Some(value) = std::env::var_os("FC_STUDIO_FFMPEG") {
            return Self::with_path(PathBuf::from(value));
        }

        let mut candidates = Vec::new();
        if let Ok(executable) = std::env::current_exe() {
            if let Some(directory) = executable.parent() {
                candidates.push(directory.join("ffmpeg.exe"));
                candidates.push(directory.join("binaries/ffmpeg.exe"));
                candidates.push(directory.join("sidecars/ffmpeg.exe"));
            }
            if let Ok(directory) = std::env::current_dir() {
                candidates.push(directory.join(".tools/ffmpeg/ffmpeg.exe"));
                candidates.push(directory.join(".tools/ffmpeg/ffmpeg"));
                candidates.push(directory.join("apps/desktop/src-tauri/binaries/ffmpeg.exe"));
            }
        }
        #[cfg(windows)]
        let binary_name = "ffmpeg.exe";
        #[cfg(not(windows))]
        let binary_name = "ffmpeg";
        if let Some(paths) = std::env::var_os("PATH") {
            for directory in std::env::split_paths(&paths) {
                candidates.push(directory.join(binary_name));
            }
        }
        candidates.into_iter().find(|path| path.is_file())
            .map(Self::with_path)
            .unwrap_or_else(|| Err(AppError::new("ffmpeg_not_found", "ffmpeg.exe and its companion ffprobe.exe were not found; bundle both beside the application or set FC_STUDIO_FFMPEG")))
    }

    pub fn ffmpeg_path(&self) -> &Path {
        &self.ffmpeg
    }
    pub fn ffprobe_path(&self) -> &Path {
        &self.ffprobe
    }

    /// Small fixed-size local posters with a deadline and the same bounded pipe as ffprobe.
    pub fn poster_jpeg(&self, source: &VideoSource) -> Result<Vec<u8>, AppError> {
        let VideoSource::File(path) = source else {
            return Err(AppError::validation(
                "Only local clips can request a poster",
            ));
        };
        source.validate()?;
        let mut cmd = cli_command(&self.ffmpeg);
        cmd.args([
            "-v",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-an",
            "-sn",
            "-dn",
            "-frames:v",
            "1",
            "-vf",
            "scale=224:126:force_original_aspect_ratio=increase,crop=224:126",
            "-threads:v",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "5",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped());
        let (status, jpeg, stderr) = bounded_output(cmd, Duration::from_secs(10))?;
        if !status.success() || !jpeg.starts_with(&[0xff, 0xd8]) || !jpeg.ends_with(&[0xff, 0xd9]) {
            return Err(AppError::new("video_poster", bounded_message(&stderr)));
        }
        Ok(jpeg)
    }

    pub fn probe(&self, source: &VideoSource) -> Result<VideoInfo, AppError> {
        source.validate()?;
        let mut command = cli_command(&self.ffprobe);
        command.args(["-v", "error", "-rw_timeout", "10000000", "-protocol_whitelist", source.protocols(), "-select_streams", "v:0", "-show_entries", "format=duration:stream=codec_type,width,height,avg_frame_rate,r_frame_rate,duration,nb_frames:stream_side_data=rotation", "-of", "json", "-i"])
            .arg(source.argument())
            .stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped());
        let (status, stdout, stderr) = bounded_output(command, Duration::from_secs(20))?;
        if !status.success() {
            return Err(AppError::new("ffprobe_failed", bounded_message(&stderr)));
        }
        parse_probe(&stdout)
    }
}

fn parse_probe(bytes: &[u8]) -> Result<VideoInfo, AppError> {
    let document: Value = serde_json::from_slice(bytes)
        .map_err(|error| AppError::new("ffprobe_json", format!("invalid ffprobe JSON: {error}")))?;
    let streams = document
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("ffprobe_json", "ffprobe did not return streams"))?;
    let stream = streams
        .iter()
        .find(|stream| stream.get("codec_type").and_then(Value::as_str) == Some("video"))
        .ok_or_else(|| AppError::new("video_stream", "input contains no video stream"))?;
    let mut width = json_u32(stream.get("width"), "video width")?;
    let mut height = json_u32(stream.get("height"), "video height")?;
    // FFmpeg auto-rotates phone footage before producing the raw NV12 planes.
    if stream["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["rotation"].as_i64())
        .any(|degrees| degrees.rem_euclid(180) == 90)
    {
        std::mem::swap(&mut width, &mut height);
    }
    plane_uv_len(width, height)?;
    let rate = stream
        .get("avg_frame_rate")
        .and_then(Value::as_str)
        .filter(|value| !value.starts_with("0/"))
        .or_else(|| stream.get("r_frame_rate").and_then(Value::as_str))
        .ok_or_else(|| {
            AppError::new(
                "video_frame_rate",
                "ffprobe did not report a valid frame rate",
            )
        })?;
    let source_frame_rate = parse_rate(rate)?;
    let format_duration = document
        .get("format")
        .and_then(|format| format.get("duration"))
        .and_then(number_from_value);
    let stream_duration = stream.get("duration").and_then(number_from_value);
    let duration_seconds = stream_duration
        .or(format_duration)
        .filter(|duration| duration.is_finite() && *duration > 0.0)
        .ok_or_else(|| {
            AppError::new(
                "video_duration",
                "ffprobe did not report a finite positive duration",
            )
        })?;
    let duration_ms = (duration_seconds * 1_000.0).round();
    if !duration_ms.is_finite() || duration_ms < 1.0 || duration_ms > u64::MAX as f64 {
        return Err(AppError::new(
            "video_duration",
            "video duration is outside supported range",
        ));
    }
    let loop_period = stream
        .get("nb_frames")
        .and_then(Value::as_str)
        .and_then(|n| n.parse::<u64>().ok())
        .filter(|n| {
            *n > 0
                && stream.get("r_frame_rate") == stream.get("avg_frame_rate")
                && stream_duration.is_some_and(|seconds| {
                    let frames = seconds * f64::from(source_frame_rate.numerator)
                        / f64::from(source_frame_rate.denominator);
                    (frames - *n as f64).abs() < 0.001
                })
        });
    let info = VideoInfo {
        loop_period,
        width,
        height,
        duration_ms: duration_ms as u64,
        source_frame_rate,
    };
    validate_info(&info)?;
    Ok(info)
}

fn number_from_value(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse::<f64>().ok())
}

fn json_u32(value: Option<&Value>, label: &str) -> Result<u32, AppError> {
    value
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| {
            AppError::new(
                "video_dimensions",
                format!("ffprobe returned invalid {label}"),
            )
        })
}

fn parse_rate(value: &str) -> Result<FrameRate, AppError> {
    let (numerator, denominator) = value
        .split_once('/')
        .ok_or_else(|| AppError::new("video_frame_rate", format!("invalid frame rate: {value}")))?;
    let numerator = numerator
        .parse::<u32>()
        .map_err(|_| AppError::new("video_frame_rate", "invalid frame rate numerator"))?;
    let denominator = denominator
        .parse::<u32>()
        .map_err(|_| AppError::new("video_frame_rate", "invalid frame rate denominator"))?;
    FrameRate::new(numerator, denominator)
}

/// Exact offline decoder. Frames are produced in the requested CFR timebase
/// and `frame_count()` is floor(duration_ms × FPS); index `n` corresponds to
/// precisely `n × denominator / numerator` seconds.
pub struct ExportDecoder {
    sidecar: FfmpegSidecar,
    source: VideoSource,
    info: VideoInfo,
    output_rate: FrameRate,
    duration_ms: u64,
    frame_count: u64,
    next_index: u64,
    hardware: bool,
    looped: bool,
    raw: Option<RawDecoder>,
    ring: Nv12FrameRing,
}

impl ExportDecoder {
    /// Decode a background repeatedly for the full export duration.
    pub fn open_looped(
        sidecar: FfmpegSidecar,
        source: VideoSource,
        output_rate: FrameRate,
        duration_ms: u64,
    ) -> Result<Self, AppError> {
        let info = sidecar.probe(&source)?;
        Self::with_info(sidecar, source, info, output_rate, duration_ms, true)
    }

    /// Keep the source-rate timeline used by PreviewDecoder. Padding the
    /// pull-based decoder budget by one sample covers fractional last frames.
    pub fn open_scene_loop(
        sidecar: FfmpegSidecar,
        source: VideoSource,
        duration_ms: u64,
    ) -> Result<Self, AppError> {
        let info = sidecar.probe(&source)?;
        let rate = info.source_frame_rate;
        let sample_ms = (1000 * u64::from(rate.denominator)).div_ceil(u64::from(rate.numerator));
        Self::with_info(
            sidecar,
            source,
            info,
            rate,
            duration_ms.saturating_add(sample_ms),
            true,
        )
    }

    pub fn open(
        sidecar: FfmpegSidecar,
        source: VideoSource,
        output_rate: FrameRate,
        duration_ms: u64,
    ) -> Result<Self, AppError> {
        let info = sidecar.probe(&source)?;
        Self::from_info(sidecar, source, info, output_rate, duration_ms)
    }

    pub fn from_info(
        sidecar: FfmpegSidecar,
        source: VideoSource,
        info: VideoInfo,
        output_rate: FrameRate,
        duration_ms: u64,
    ) -> Result<Self, AppError> {
        Self::with_info(sidecar, source, info, output_rate, duration_ms, false)
    }

    fn with_info(
        sidecar: FfmpegSidecar,
        source: VideoSource,
        info: VideoInfo,
        output_rate: FrameRate,
        duration_ms: u64,
        looped: bool,
    ) -> Result<Self, AppError> {
        source.validate()?;
        validate_info(&info)?;
        FrameRate::new(output_rate.numerator, output_rate.denominator)?;
        let frame_count = output_rate.frame_count(duration_ms)?;
        let hardware = cfg!(windows);
        let mut decoder = Self {
            sidecar,
            source,
            info,
            output_rate,
            duration_ms,
            frame_count,
            next_index: 0,
            hardware,
            looped,
            raw: None,
            ring: Nv12FrameRing::new(),
        };
        decoder.start_raw(0)?;
        Ok(decoder)
    }

    pub fn info(&self) -> &VideoInfo {
        &self.info
    }
    pub fn frame_rate(&self) -> FrameRate {
        self.output_rate
    }
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }
    pub fn ring(&self) -> &Nv12FrameRing {
        &self.ring
    }

    /// Return frame `index`, discarding intermediate output if necessary.
    /// Seeking backwards restarts FFmpeg and reproduces the same CFR sequence.
    pub fn frame(&mut self, index: u64) -> Result<Nv12Frame, AppError> {
        if index >= self.frame_count {
            return Err(AppError::validation(format!(
                "frame index {index} is outside export frame count {}",
                self.frame_count
            )));
        }
        if let Some(frame) = self.ring.get(index) {
            return Ok(frame.clone());
        }
        if index < self.next_index {
            self.start_raw(0)?;
        }
        let mut found = None;
        while self.next_index <= index {
            found = Some(self.read_next()?);
        }
        found.ok_or_else(|| {
            AppError::new(
                "video_frame",
                "decoder reached the end before requested frame",
            )
        })
    }

    pub fn next_frame(&mut self) -> Result<Option<Nv12Frame>, AppError> {
        if self.next_index >= self.frame_count {
            return Ok(None);
        }
        self.read_next().map(Some)
    }

    fn read_next(&mut self) -> Result<Nv12Frame, AppError> {
        let index = self.next_index;
        let raw = self
            .raw
            .as_mut()
            .ok_or_else(|| AppError::new("video_decoder", "decoder process is unavailable"))?;
        let mut bytes = vec![
            0;
            plane_y_len(self.info.width, self.info.height)?
                + plane_uv_len(self.info.width, self.info.height)?
        ];
        match raw.stdout.read_exact(&mut bytes) {
            Ok(()) => {
                let frame = Nv12Frame::from_bytes(self.info.width, self.info.height, index, bytes)?;
                self.next_index += 1;
                self.ring.push(frame.clone());
                Ok(frame)
            }
            Err(error) => {
                let message = self.finish_raw_error(error)?;
                if index == 0 && self.hardware {
                    self.hardware = false;
                    self.start_raw(0)?;
                    let retry = self.raw.as_mut().ok_or_else(|| {
                        AppError::new("video_decoder", "software decoder process is unavailable")
                    })?;
                    let mut retry_bytes =
                        vec![
                            0;
                            plane_y_len(self.info.width, self.info.height)?
                                + plane_uv_len(self.info.width, self.info.height)?
                        ];
                    retry.stdout.read_exact(&mut retry_bytes).map_err(|retry_error| AppError::new("ffmpeg_decode", format!("hardware decode failed ({message}); software fallback failed: {retry_error}")))?;
                    let frame = Nv12Frame::from_bytes(
                        self.info.width,
                        self.info.height,
                        index,
                        retry_bytes,
                    )?;
                    self.next_index += 1;
                    self.ring.push(frame.clone());
                    Ok(frame)
                } else {
                    Err(AppError::new("ffmpeg_decode", message))
                }
            }
        }
    }

    fn start_raw(&mut self, first_index: u64) -> Result<(), AppError> {
        let mut old = self.raw.take();
        if let Some(mut raw) = old.take() {
            raw.stop();
        }
        self.raw = Some(RawDecoder::spawn(
            &self.sidecar,
            &self.source,
            &self.info,
            self.output_rate,
            Some(self.frame_count),
            first_index,
            self.looped,
            self.hardware,
        )?);
        self.next_index = first_index;
        self.ring.clear();
        Ok(())
    }

    fn finish_raw_error(&mut self, error: std::io::Error) -> Result<String, AppError> {
        let Some(mut raw) = self.raw.take() else {
            return Err(AppError::new("ffmpeg_decode", error.to_string()));
        };
        let diagnostic = raw.finish();
        Ok(if error.kind() == ErrorKind::UnexpectedEof {
            format!("FFmpeg ended before frame data was complete. {diagnostic}")
        } else {
            format!("could not read frame from FFmpeg: {error}. {diagnostic}")
        })
    }
}

impl Drop for ExportDecoder {
    fn drop(&mut self) {
        if let Some(mut raw) = self.raw.take() {
            raw.stop();
        }
    }
}

/// Asynchronous decoder with one pending playhead request and a four-frame
/// look-ahead ring. Forward playback and EOF looping retain the same process;
/// seeks cancel it and restart an exact CFR sequence.
pub struct PreviewDecoder {
    info: VideoInfo,
    output_rate: FrameRate,
    looped: bool,
    shared: Arc<PreviewShared>,
    worker: Option<JoinHandle<()>>,
}

struct PreviewRequest {
    index: u64,
    generation: u64,
}

struct PreviewShared {
    pending: Mutex<Option<PreviewRequest>>,
    ready: Condvar,
    active_child: Mutex<Option<Arc<Mutex<Option<Child>>>>>,
    ring: Mutex<Nv12FrameRing>,
    requested_index: AtomicU64,
    generation: AtomicU64,
    stop: AtomicBool,
    last_error: Mutex<Option<AppError>>,
    process_starts: AtomicU64,
}

impl PreviewDecoder {
    pub fn open(
        sidecar: FfmpegSidecar,
        source: VideoSource,
        looped: bool,
    ) -> Result<Self, AppError> {
        let info = sidecar.probe(&source)?;
        validate_info(&info)?;
        let output_rate = info.source_frame_rate;
        let count = output_rate.frame_count(info.duration_ms)?.max(1);
        let shared = Arc::new(PreviewShared {
            pending: Mutex::new(None),
            ready: Condvar::new(),
            active_child: Mutex::new(None),
            ring: Mutex::new(Nv12FrameRing::new()),
            requested_index: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            last_error: Mutex::new(None),
            process_starts: AtomicU64::new(0),
        });
        let worker_shared = Arc::clone(&shared);
        let worker_info = info.clone();
        let worker = thread::Builder::new()
            .name("media-preview-decoder".into())
            .spawn(move || {
                preview_worker(
                    sidecar,
                    source,
                    worker_info,
                    output_rate,
                    count,
                    looped,
                    worker_shared,
                )
            })
            .map_err(|error| {
                AppError::new(
                    "video_worker",
                    format!("cannot start preview decoder: {error}"),
                )
            })?;
        Ok(Self {
            info,
            output_rate,
            looped,
            shared,
            worker: Some(worker),
        })
    }

    pub fn info(&self) -> &VideoInfo {
        &self.info
    }
    pub fn is_looped(&self) -> bool {
        self.looped
    }

    pub fn request(&self, playhead_ms: u64) -> Result<u64, AppError> {
        self.request_frame(self.output_rate.frame_at_ms(playhead_ms)?)
    }

    /// Select an absolute frame in the preview's CFR timeline. A looped source
    /// retains the absolute index across EOF, matching looped export sampling.
    pub fn request_frame(&self, frame_index: u64) -> Result<u64, AppError> {
        let count = self.output_rate.frame_count(self.info.duration_ms)?.max(1);
        let index = if self.looped {
            frame_index
        } else {
            frame_index.min(count - 1)
        };
        let previous = self.shared.requested_index.swap(index, Ordering::AcqRel);
        let forward_delta = index.saturating_sub(previous);
        let backward = index < previous;
        let jump_threshold = self.output_rate.frame_count(500)?.max(RING_CAPACITY as u64);
        let cancel = backward || forward_delta > jump_threshold;
        let mut pending = self
            .shared
            .pending
            .lock()
            .map_err(|_| AppError::new("video_worker", "preview request lock was poisoned"))?;
        let generation = if cancel {
            self.shared.generation.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            self.shared.generation.load(Ordering::Acquire)
        };
        *pending = Some(PreviewRequest { index, generation });
        if cancel {
            kill_preview_child(&self.shared);
        }
        drop(pending);
        self.shared.ready.notify_one();
        Ok(index)
    }

    /// Return the requested playhead frame once available. Frames being decoded
    /// ahead remain internal until a later playhead request selects them.
    pub fn newest_frame(&self) -> Result<Option<Nv12Frame>, AppError> {
        Ok(self.newest_frame_shared()?.map(|frame| (*frame).clone()))
    }

    /// Borrow the requested frame for upload without copying its pixel planes.
    /// Drop the handle after upload so the worker can recycle the storage.
    pub fn newest_frame_shared(&self) -> Result<Option<Arc<Nv12Frame>>, AppError> {
        let index = self.shared.requested_index.load(Ordering::Acquire);
        self.shared
            .ring
            .lock()
            .map(|ring| ring.shared_frame(index).cloned())
            .map_err(|_| AppError::new("video_worker", "preview ring lock was poisoned"))
    }

    pub fn frames(&self) -> Result<Vec<Nv12Frame>, AppError> {
        self.shared
            .ring
            .lock()
            .map(|ring| ring.frames.iter().map(|frame| (**frame).clone()).collect())
            .map_err(|_| AppError::new("video_worker", "preview ring lock was poisoned"))
    }

    pub fn last_error(&self) -> Result<Option<AppError>, AppError> {
        self.shared
            .last_error
            .lock()
            .map(|error| error.clone())
            .map_err(|_| AppError::new("video_worker", "preview error lock was poisoned"))
    }

    /// Diagnostic count, useful for detecting accidental per-frame restarts.
    pub fn process_starts(&self) -> u64 {
        self.shared.process_starts.load(Ordering::Acquire)
    }
}

impl Drop for PreviewDecoder {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.ready.notify_all();
        kill_preview_child(&self.shared);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn kill_preview_child(shared: &PreviewShared) {
    if let Ok(active) = shared.active_child.lock() {
        if let Some(child) = active.as_ref() {
            if let Ok(mut child) = child.lock() {
                if let Some(process) = child.as_mut() {
                    let _ = process.kill();
                }
            }
        }
    }
}

fn publish_preview_process(shared: &PreviewShared, raw: &mut RawDecoder, generation: u64) -> bool {
    if let Ok(mut active) = shared.active_child.lock() {
        if shared.stop.load(Ordering::Acquire)
            || shared.generation.load(Ordering::Acquire) != generation
        {
            raw.stop();
            return false;
        }
        *active = Some(Arc::clone(&raw.child));
        shared.process_starts.fetch_add(1, Ordering::AcqRel);
        true
    } else {
        raw.stop();
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn preview_worker(
    sidecar: FfmpegSidecar,
    source: VideoSource,
    info: VideoInfo,
    rate: FrameRate,
    count: u64,
    looped: bool,
    shared: Arc<PreviewShared>,
) {
    let mut raw: Option<RawDecoder> = None;
    let mut next_index = 0;
    let mut process_generation = 0;
    // A far scrub into a short CFR clip should discard at most one clip,
    // not e.g. 12,000 frames. Ring keys remain absolute across boundaries.
    // Never apply a rounded duration modulo to VFR sources.
    let decode_start = |n| {
        if looped {
            info.loop_period.map_or(n, |period| n % period)
        } else {
            n
        }
    };
    let mut hardware = cfg!(windows);
    while !shared.stop.load(Ordering::Acquire) {
        let request = {
            let Ok(mut pending) = shared.pending.lock() else {
                return;
            };
            while pending.is_none() && !shared.stop.load(Ordering::Acquire) {
                match shared
                    .ready
                    .wait_timeout(pending, Duration::from_millis(50))
                {
                    Ok((next, _)) => pending = next,
                    Err(_) => return,
                }
            }
            if shared.stop.load(Ordering::Acquire) {
                break;
            }
            pending.take()
        };
        let Some(PreviewRequest { index, generation }) = request else {
            continue;
        };
        if generation != shared.generation.load(Ordering::Acquire) {
            continue;
        }
        let cached = shared
            .ring
            .lock()
            .ok()
            .is_some_and(|ring| ring.get(index).is_some());
        if raw.is_none() || generation != process_generation {
            if let Some(mut old) = raw.take() {
                old.stop();
            }
            if let Ok(mut ring) = shared.ring.lock() {
                ring.clear();
            }
            if shared.stop.load(Ordering::Acquire) {
                break;
            }
            match RawDecoder::spawn(
                &sidecar,
                &source,
                &info,
                rate,
                None,
                decode_start(index),
                looped,
                hardware,
            ) {
                Ok(mut process) => {
                    if !publish_preview_process(&shared, &mut process, generation) {
                        continue;
                    }
                    raw = Some(process);
                    next_index = index;
                    process_generation = generation;
                }
                Err(error) => {
                    set_preview_error(&shared, error);
                    continue;
                }
            }
        }

        let already_ahead = if cached {
            let delta = next_index.saturating_sub(index);
            delta.min(RING_CAPACITY as u64)
        } else {
            0
        };
        let target_count = if looped {
            RING_CAPACITY as u64
        } else {
            (count - index).min(RING_CAPACITY as u64)
        };
        let skip = if cached {
            0
        } else {
            index.saturating_sub(next_index)
        };
        let reads = skip + target_count.saturating_sub(already_ahead);
        for _ in 0..reads {
            if shared.stop.load(Ordering::Acquire)
                || shared.generation.load(Ordering::Acquire) != process_generation
            {
                break;
            }
            // Refill the evicted slot outside the ring lock. Plane sizes were
            // validated before starting this worker and stay fixed for the clip.
            let Ok(mut ring) = shared.ring.lock() else {
                return;
            };
            let recycled = if ring.len() == RING_CAPACITY {
                ring.frames.pop_front().and_then(Arc::into_inner)
            } else {
                None
            };
            drop(ring);
            let mut frame = recycled.unwrap_or_else(|| {
                let pixels = info.width as usize * info.height as usize;
                Nv12Frame {
                    width: info.width,
                    height: info.height,
                    frame_index: next_index,
                    y: vec![0; pixels],
                    uv: vec![0; pixels / 2],
                }
            });
            frame.frame_index = next_index;
            let result = raw
                .as_mut()
                .ok_or_else(|| AppError::new("video_worker", "preview process disappeared"))
                .and_then(|raw| {
                    frame
                        .read_planes(&mut raw.stdout)
                        .map_err(|error| AppError::new("ffmpeg_decode", error.to_string()))
                });
            if let Err(error) = result {
                if shared.stop.load(Ordering::Acquire)
                    || shared.generation.load(Ordering::Acquire) != process_generation
                {
                    break;
                }
                if hardware {
                    hardware = false;
                    if let Some(mut old) = raw.take() {
                        old.stop();
                    }
                    if shared.stop.load(Ordering::Acquire) {
                        break;
                    }
                    match RawDecoder::spawn(
                        &sidecar,
                        &source,
                        &info,
                        rate,
                        None,
                        decode_start(next_index),
                        looped,
                        false,
                    ) {
                        Ok(mut process) => {
                            if !publish_preview_process(&shared, &mut process, generation) {
                                break;
                            }
                            if shared.stop.load(Ordering::Acquire)
                                || shared.generation.load(Ordering::Acquire) != generation
                            {
                                process.stop();
                                break;
                            }
                            let retry = frame.read_planes(&mut process.stdout);
                            raw = Some(process);
                            if let Err(retry_error) = retry {
                                set_preview_error(
                                    &shared,
                                    AppError::new(
                                        "ffmpeg_decode",
                                        format!("software fallback failed: {retry_error}"),
                                    ),
                                );
                                break;
                            }
                        }
                        Err(retry_error) => {
                            set_preview_error(&shared, retry_error);
                            break;
                        }
                    }
                } else {
                    set_preview_error(&shared, error);
                    if let Some(mut old) = raw.take() {
                        old.stop();
                    }
                    break;
                }
            }
            if shared.stop.load(Ordering::Acquire)
                || shared.generation.load(Ordering::Acquire) != process_generation
            {
                break;
            }
            if let Ok(mut ring) = shared.ring.lock() {
                ring.push(frame);
            }
            next_index = next_index.saturating_add(1);
        }
    }
    if let Some(mut process) = raw {
        process.stop();
    }
    if let Ok(mut active) = shared.active_child.lock() {
        *active = None;
    }
}

fn set_preview_error(shared: &PreviewShared, error: AppError) {
    if let Ok(mut last_error) = shared.last_error.lock() {
        *last_error = Some(error);
    }
}

fn base_ffmpeg(
    sidecar: &FfmpegSidecar,
    source: &VideoSource,
    hardware: bool,
    looped: bool,
) -> Result<Command, AppError> {
    source.validate()?;
    let mut command = cli_command(&sidecar.ffmpeg);
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    command.args([
        "-rw_timeout",
        "10000000",
        "-protocol_whitelist",
        source.protocols(),
    ]);
    if hardware {
        command.args(["-hwaccel", "d3d11va", "-hwaccel_output_format", "d3d11"]);
    }
    // -stream_loop is an input option and makes a looped background generate
    // the first frame continuously after EOF without a renderer-side pause.
    if looped {
        // Only decode the selected video. The project's song is mixed separately.
        command.args(["-stream_loop", "-1", "-an", "-sn", "-dn"]);
    }
    command.arg("-i").arg(source.argument());
    command.args(["-map", "0:v:0"]);
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    Ok(command)
}

// A 1080p NV12 frame is about 3 MiB. A larger pipe lets the sidecar
// transfer it without synchronizing with the reader every few KiB.
#[cfg(windows)]
fn configure_video_pipe(command: &mut Command) -> Result<fs::File, AppError> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Pipes::CreatePipe;

    let mut read = std::ptr::null_mut();
    let mut write = std::ptr::null_mut();
    // SAFETY: both output pointers are valid and each successful handle
    // is transferred exactly once. Command duplicates the writer for the child.
    unsafe {
        if CreatePipe(&mut read, &mut write, std::ptr::null(), 1024 * 1024) == 0 {
            return Err(AppError::new(
                "ffmpeg_pipe",
                std::io::Error::last_os_error().to_string(),
            ));
        }
        let reader = fs::File::from_raw_handle(read);
        command.stdout(Stdio::from(OwnedHandle::from_raw_handle(write)));
        Ok(reader)
    }
}

struct RawDecoder {
    stdout: Box<dyn Read + Send>,
    child: Arc<Mutex<Option<Child>>>,
    stderr_thread: Option<JoinHandle<String>>,
}

impl RawDecoder {
    #[allow(clippy::too_many_arguments)]
    fn spawn(
        sidecar: &FfmpegSidecar,
        source: &VideoSource,
        info: &VideoInfo,
        rate: FrameRate,
        frame_count: Option<u64>,
        first_index: u64,
        looped: bool,
        hardware: bool,
    ) -> Result<Self, AppError> {
        let mut command = base_ffmpeg(sidecar, source, hardware, looped)?;
        let mut filters = Vec::new();
        if hardware {
            filters.push("hwdownload".to_owned());
            filters.push("format=nv12".to_owned());
        }
        if looped && info.loop_period.is_some() {
            // The demuxer adds *container* duration at each wrap. Even muted AAC
            // priming can insert a duplicate frame every few cycles. For a known
            // CFR clip count displayed frames instead; VFR retains its real PTS.
            let source_rate = info.source_frame_rate;
            filters.push(format!(
                "settb=expr={}/{},setpts=N",
                source_rate.denominator, source_rate.numerator
            ));
        }
        filters.push(format!(
            "fps=fps={}:start_time=0:round=near",
            rate.ffmpeg_value()
        ));
        if first_index > 0 {
            filters.push(format!("select=gte(n\\,{first_index})"));
        }
        filters.push("scale=in_range=auto:out_range=tv:out_color_matrix=bt709".to_owned());
        filters.push("format=nv12".to_owned());
        let filter = filters.join(",");
        command.args([
            "-filter_threads",
            "4",
            "-threads:v",
            "1",
            "-vf",
            &filter,
            "-an",
            "-sn",
            "-dn",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "nv12",
            "-f",
            "rawvideo",
        ]);
        if let Some(count) = frame_count {
            let remaining = count.saturating_sub(first_index);
            command.args(["-frames:v", &remaining.to_string()]);
        }
        command.arg("pipe:1");
        #[cfg(windows)]
        let reader = configure_video_pipe(&mut command)?;
        let mut process = command.spawn().map_err(|error| {
            AppError::new("ffmpeg_spawn", format!("cannot start ffmpeg: {error}"))
        })?;
        #[cfg(not(windows))]
        let reader = process
            .stdout
            .take()
            .ok_or_else(|| AppError::new("ffmpeg_pipe", "ffmpeg stdout pipe is unavailable"))?;
        let stderr = process
            .stderr
            .take()
            .ok_or_else(|| AppError::new("ffmpeg_pipe", "ffmpeg stderr pipe is unavailable"))?;
        let stderr_thread = Some(collect_stderr(stderr));
        Ok(Self {
            stdout: Box::new(reader),
            child: Arc::new(Mutex::new(Some(process))),
            stderr_thread,
        })
    }

    fn finish(&mut self) -> String {
        let status = self.wait_child();
        let stderr = self
            .stderr_thread
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();
        match status {
            Some(Ok(status)) if !status.success() => {
                format!("FFmpeg exited with {status}: {stderr}")
            }
            Some(Err(error)) => format!("could not wait for FFmpeg: {error}; {stderr}"),
            _ if !stderr.is_empty() => stderr,
            _ => "FFmpeg produced incomplete output".to_owned(),
        }
    }

    fn wait_child(&mut self) -> Option<std::io::Result<std::process::ExitStatus>> {
        let mut child = self.child.lock().ok()?;
        let mut process = child.take()?;
        Some(process.wait())
    }

    fn stop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            if let Some(process) = child.as_mut() {
                let _ = process.kill();
                let _ = process.wait();
            }
            *child = None;
        }
        if let Some(thread) = self.stderr_thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for RawDecoder {
    fn drop(&mut self) {
        self.stop();
    }
}

fn collect_stderr(mut stderr: ChildStderr) -> JoinHandle<String> {
    thread::spawn(move || {
        let mut retained = Vec::with_capacity(STDERR_LIMIT);
        let mut buffer = [0u8; 1024];
        loop {
            match stderr.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    if retained.len() < STDERR_LIMIT {
                        let take = count.min(STDERR_LIMIT - retained.len());
                        retained.extend_from_slice(&buffer[..take]);
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&retained).trim().to_owned()
    })
}

fn cli_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

fn read_bounded(mut reader: impl Read, limit: usize) -> Vec<u8> {
    let mut retained = Vec::with_capacity(limit);
    let mut buffer = [0u8; 4096];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                let take = count.min(limit.saturating_sub(retained.len()));
                retained.extend_from_slice(&buffer[..take]);
            }
        }
    }
    retained
}

fn bounded_output(
    mut command: Command,
    timeout: Duration,
) -> Result<(std::process::ExitStatus, Vec<u8>, String), AppError> {
    let mut child = command.spawn().map_err(|error| {
        AppError::new("ffprobe_spawn", format!("cannot start ffprobe: {error}"))
    })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::new("ffprobe_pipe", "ffprobe stdout is unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::new("ffprobe_pipe", "ffprobe stderr is unavailable"))?;
    let output_thread = thread::spawn(move || read_bounded(stdout, 64 * 1024));
    let error_thread = thread::spawn(move || read_bounded(stderr, STDERR_LIMIT));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(AppError::new(
                    "ffprobe_timeout",
                    "ffprobe exceeded its 20 second metadata deadline",
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(AppError::new("ffprobe_wait", error.to_string()));
            }
        }
    };
    let stdout = output_thread.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&error_thread.join().unwrap_or_default()).into_owned();
    status.map(|status| (status, stdout, stderr))
}

fn validate_info(info: &VideoInfo) -> Result<(), AppError> {
    if info.width == 0 || info.height == 0 {
        return Err(AppError::validation("video dimensions must be positive"));
    }
    frame_byte_len(info.width, info.height)?;
    FrameRate::new(
        info.source_frame_rate.numerator,
        info.source_frame_rate.denominator,
    )?;
    Ok(())
}

fn bounded_message(message: &str) -> String {
    let message = message.trim();
    if message.len() > STDERR_LIMIT {
        let mut end = STDERR_LIMIT;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &message[..end])
    } else {
        message.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_count_uses_rational_floor_and_timebase() {
        let fps = FrameRate::new(30_000, 1_001).unwrap();
        assert_eq!(fps.frame_count(1_001).unwrap(), 30);
        assert_eq!(fps.frame_at_ms(1_000).unwrap(), 30);
        let invalid = FrameRate {
            numerator: 30,
            denominator: 0,
        };
        assert!(invalid.frame_count(1_000).is_err());
        assert!(invalid.frame_at_ms(1_000).is_err());
    }

    #[test]
    fn nv12_ring_evicts_oldest_after_four_frames() {
        let mut ring = Nv12FrameRing::new();
        for index in 0..5 {
            ring.push(Nv12Frame {
                width: 2,
                height: 2,
                frame_index: index,
                y: vec![0; 4],
                uv: vec![128; 2],
            });
        }
        assert_eq!(ring.capacity(), 4);
        assert_eq!(ring.len(), 4);
        assert!(ring.get(0).is_none());
        assert_eq!(ring.newest().map(|frame| frame.frame_index), Some(4));
    }

    #[test]
    fn rejects_odd_nv12_dimensions_and_non_http_urls() {
        assert!(Nv12Frame::from_bytes(3, 2, 0, vec![]).is_err());
        assert!(VideoSource::url("file:///C:/secret.mp4").is_err());
        assert!(VideoSource::url("https://user:password@example.com/video.mp4").is_err());
        assert!(
            VideoSource::Url(Url::parse("file:///C:/secret.mp4").unwrap())
                .validate()
                .is_err()
        );
        assert!(frame_byte_len(65_536, 65_536).is_err());
        assert!(frame_byte_len(0, 2).is_err());
        let diagnostic = "ế".repeat(STDERR_LIMIT);
        assert!(bounded_message(&diagnostic).len() <= STDERR_LIMIT + 3);
    }

    #[test]
    fn parses_probe_metadata_without_float_rate_conversion() {
        let document = br#"{"format":{"duration":"2.5"},"streams":[{"codec_type":"video","width":640,"height":360,"avg_frame_rate":"30000/1001","r_frame_rate":"30/1"}]}"#;
        let info = parse_probe(document).unwrap();
        assert_eq!(info.width, 640);
        assert_eq!(info.duration_ms, 2_500);
        assert_eq!(
            info.source_frame_rate,
            FrameRate::new(30_000, 1_001).unwrap()
        );
    }
}
