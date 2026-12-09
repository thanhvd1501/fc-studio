//! Real sidecar tests for remote sources and presentation timestamps.

use media_decoder::video::{ExportDecoder, FfmpegSidecar, FrameRate, VideoSource};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn test_tools() -> Option<FfmpegSidecar> {
    let explicit = std::env::var_os("FC_STUDIO_FFMPEG").map(PathBuf::from);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    explicit
        .into_iter()
        .chain([
            root.join(".tools/ffmpeg/ffmpeg.exe"),
            root.join(".tools/ffmpeg/ffmpeg"),
        ])
        .find(|path| path.is_file())
        .and_then(|path| FfmpegSidecar::with_path(path).ok())
}

struct Fixture {
    directory: PathBuf,
    video: PathBuf,
}

impl Fixture {
    fn new(sidecar: &FfmpegSidecar, variable_rate: bool) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("fc-video-url-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&directory).expect("create video fixture directory");
        let raw = directory.join("indexed.yuv");
        let video = directory.join("indexed.mkv");
        let fixture = Self { directory, video };
        let mut pixels = Vec::new();
        for index in 0..30u8 {
            pixels.extend(std::iter::repeat_n(16 + index * 6, 64 * 48));
            pixels.extend(std::iter::repeat_n(128, 64 * 48 / 2));
        }
        fs::write(&raw, pixels).expect("write indexed YUV fixture");
        let mut command = Command::new(sidecar.ffmpeg_path());
        command
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "yuv420p",
                "-video_size",
                "64x48",
                "-framerate",
                "30",
                "-i",
            ])
            .arg(&raw);
        if variable_rate {
            // Keep original PTS: 0, .1, .3, .5, .7, .9 seconds.
            command.args([
                "-vf",
                "select=eq(n\\,0)+eq(n\\,3)+eq(n\\,9)+eq(n\\,15)+eq(n\\,21)+eq(n\\,27)",
                "-fps_mode",
                "vfr",
            ]);
        }
        let output = command
            .args([
                "-an",
                "-c:v",
                "ffv1",
                "-pix_fmt",
                "yuv420p",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-y",
            ])
            .arg(&fixture.video)
            .stdin(Stdio::null())
            .output()
            .expect("run FFmpeg fixture generator");
        assert!(
            output.status.success(),
            "fixture generation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        fixture
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// Small loopback origin supporting independent probe/decode requests and byte
/// ranges. It never waits indefinitely for a client during test cleanup.
struct HttpVideo {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    requests: Arc<AtomicUsize>,
    ranges: Arc<AtomicUsize>,
    worker: Option<JoinHandle<()>>,
}

impl HttpVideo {
    fn new(bytes: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local video HTTP origin");
        let address = listener.local_addr().expect("HTTP address");
        let stopped = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(AtomicUsize::new(0));
        let ranges = Arc::new(AtomicUsize::new(0));
        let worker_stop = Arc::clone(&stopped);
        let worker_requests = Arc::clone(&requests);
        let worker_ranges = Arc::clone(&ranges);
        let worker = thread::spawn(move || {
            while !worker_stop.load(Ordering::Acquire) {
                let Ok((mut client, _)) = listener.accept() else {
                    break;
                };
                if worker_stop.load(Ordering::Acquire) {
                    break;
                }
                let _ = client.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = client.set_write_timeout(Some(Duration::from_secs(2)));
                let _ = serve_video(&mut client, &bytes, &worker_requests, &worker_ranges);
            }
        });
        Self {
            address,
            stopped,
            requests,
            ranges,
            worker: Some(worker),
        }
    }

    fn source(&self, path: &str) -> VideoSource {
        VideoSource::url(&format!("http://{}{path}", self.address)).expect("local HTTP URL")
    }
}

impl Drop for HttpVideo {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.address);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn serve_video(
    client: &mut TcpStream,
    bytes: &[u8],
    requests: &AtomicUsize,
    ranges: &AtomicUsize,
) -> std::io::Result<()> {
    let mut header = Vec::new();
    let mut chunk = [0; 1024];
    while header.len() < 8192 && !header.windows(4).any(|part| part == b"\r\n\r\n") {
        let read = client.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        header.extend_from_slice(&chunk[..read]);
    }
    let header = String::from_utf8_lossy(&header);
    let path = header
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1));
    if path != Some("/clip.mkv") {
        client.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
        return Ok(());
    }
    requests.fetch_add(1, Ordering::AcqRel);
    let range = header.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("range").then_some(value.trim())
    });
    let (start, end) = range
        .and_then(|value| value.strip_prefix("bytes="))
        .and_then(|value| value.split_once('-'))
        .and_then(|(start, end)| {
            Some((
                start.parse::<usize>().ok()?,
                end.parse::<usize>().unwrap_or(bytes.len() - 1),
            ))
        })
        .unwrap_or((0, bytes.len() - 1));
    if start >= bytes.len() || end < start {
        client.write_all(
            b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
        return Ok(());
    }
    let end = end.min(bytes.len() - 1);
    let status = if range.is_some() {
        ranges.fetch_add(1, Ordering::AcqRel);
        "206 Partial Content"
    } else {
        "200 OK"
    };
    write!(client, "HTTP/1.1 {status}\r\nContent-Type: video/x-matroska\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n", end - start + 1)?;
    if range.is_some() {
        write!(
            client,
            "Content-Range: bytes {start}-{end}/{}\r\n",
            bytes.len()
        )?;
    }
    client.write_all(b"\r\n")?;
    client.write_all(&bytes[start..=end])
}

#[test]
fn http_video_exports_exact_frames_and_seeks_over_real_sidecar() {
    let Some(sidecar) = test_tools() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let fixture = Fixture::new(&sidecar, false);
    let origin = HttpVideo::new(fs::read(&fixture.video).expect("read fixture video"));
    let mut decoder = ExportDecoder::open(
        sidecar,
        origin.source("/clip.mkv"),
        FrameRate::new(30, 1).expect("frame rate"),
        1_000,
    )
    .expect("probe and decode remote source");
    assert_eq!(decoder.frame_count(), 30);
    for index in 0..30 {
        let frame = decoder
            .next_frame()
            .expect("decode HTTP video")
            .expect("complete frame");
        assert_eq!(frame.frame_index, index);
        assert_eq!((frame.width, frame.height), (64, 48));
        assert_eq!(frame.y.len(), 64 * 48);
        assert_eq!(frame.uv.len(), 64 * 48 / 2);
        assert!(frame
            .y
            .iter()
            .all(|y| y.abs_diff(16 + index as u8 * 6) <= 1));
        assert!(frame.uv.iter().all(|uv| uv.abs_diff(128) <= 1));
    }
    assert!(decoder.next_frame().expect("export end").is_none());
    let frame = decoder
        .frame(3)
        .expect("seek remote source to earlier time");
    assert!(frame.y[0].abs_diff(34) <= 1);
    drop(decoder);
    assert!(
        origin.requests.load(Ordering::Acquire) >= 2,
        "probe and decode must both read the HTTP origin"
    );
    assert!(
        origin.ranges.load(Ordering::Acquire) >= 1,
        "origin must exercise FFmpeg's HTTP Range requests"
    );
}

#[test]
fn http_source_failure_returns_app_error() {
    let Some(sidecar) = test_tools() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let origin = HttpVideo::new(vec![0]);
    let error = sidecar
        .probe(&origin.source("/missing.mkv"))
        .expect_err("HTTP 404 must fail");
    assert_eq!(error.code, "ffprobe_failed");
    assert!(
        error.message.contains("404"),
        "HTTP status must remain diagnostic: {}",
        error.message
    );
}

#[test]
fn variable_rate_export_samples_presentation_times_and_repeats_after_seek() {
    let Some(sidecar) = test_tools() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let fixture = Fixture::new(&sidecar, true);
    let pts = Command::new(sidecar.ffprobe_path())
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "frame=best_effort_timestamp_time",
            "-of",
            "csv=p=0",
        ])
        .arg(&fixture.video)
        .output()
        .expect("probe fixture presentation timestamps");
    assert!(pts.status.success());
    let timestamps: Vec<f64> = String::from_utf8_lossy(&pts.stdout)
        .lines()
        .map(|line| line.trim().parse().expect("fixture PTS"))
        .collect();
    assert_eq!(timestamps.len(), 6);
    for (actual, expected) in timestamps.iter().zip([0.0, 0.1, 0.3, 0.5, 0.7, 0.9]) {
        assert!(
            (actual - expected).abs() < 0.000_001,
            "fixture must preserve nonuniform PTS"
        );
    }
    let mut decoder = ExportDecoder::open(
        sidecar,
        VideoSource::file(&fixture.video).expect("VFR source"),
        FrameRate::new(10, 1).expect("output FPS"),
        900,
    )
    .expect("open VFR source");
    assert_eq!(decoder.frame_count(), 9);
    // The source has six frames. Sampling t = frame / 10 fills the gaps in its
    // original PTS, rather than treating those six frames as equally spaced.
    let expected_luma = [16, 34, 34, 70, 70, 106, 106, 142, 142];
    for (index, expected) in expected_luma.iter().enumerate() {
        let frame = decoder
            .next_frame()
            .expect("VFR decode")
            .expect("output frame");
        assert_eq!(frame.frame_index, index as u64);
        assert!(
            frame.y.iter().all(|y| y.abs_diff(*expected) <= 1),
            "wrong presentation sample at output {index}: got {}",
            frame.y[0]
        );
    }
    assert!(decoder.next_frame().expect("VFR export end").is_none());
    for index in [7, 1, 4, 0] {
        let frame = decoder
            .frame(index)
            .expect("seek and repeat exact VFR sample");
        assert!(frame.y[0].abs_diff(expected_luma[index as usize]) <= 1);
    }
}
