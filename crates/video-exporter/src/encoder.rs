use super::*;
use render_engine::media::FfmpegSidecar;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

fn command(sidecar: &FfmpegSidecar) -> Command {
    let mut cmd = Command::new(sidecar.ffmpeg_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    cmd
}

fn supports(
    sidecar: &FfmpegSidecar,
    name: &str,
    w: u32,
    h: u32,
    fps: u32,
) -> Result<bool, AppError> {
    Ok(command(sidecar)
        .args([
            "-f",
            "lavfi",
            "-i",
            &format!("color=size={w}x{h}:rate={fps}"),
            "-frames:v",
            "1",
            "-pix_fmt",
            "nv12",
            "-c:v",
            name,
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(error)?
        .success())
}

pub struct Encoders {
    pub sidecar: FfmpegSidecar,
    available: Vec<&'static str>,
}
impl Encoders {
    pub fn detect() -> Result<Self, AppError> {
        let sidecar = FfmpegSidecar::discover()?;
        let mut available = Vec::new();
        for name in [
            "h264_nvenc",
            "hevc_nvenc",
            "h264_qsv",
            "h264_amf",
            "libx264",
        ] {
            if supports(&sidecar, name, 256, 256, 30)? {
                available.push(name);
            }
        }
        Ok(Self { sidecar, available })
    }

    pub fn select(&self, config: &ExportConfig) -> Result<&'static str, AppError> {
        if config.codec == VideoCodec::ProRes {
            return Err(error("ProRes is unavailable for MP4 export"));
        }
        let (width, height) = dimensions(config);
        for &name in &self.available {
            if (name == "hevc_nvenc" && config.codec != VideoCodec::Hevc)
                || (name == "h264_nvenc" && config.codec != VideoCodec::H264)
            {
                continue;
            }
            if supports(&self.sidecar, name, width, height, config.fps)? {
                return Ok(name);
            }
        }
        Err(error(
            "no working encoder for the requested resolution and frame rate",
        ))
    }
}
pub(super) fn destination_error(err: std::io::Error) -> AppError {
    use std::io::ErrorKind;
    match err.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => AppError::new(
            "export_permission",
            "Không có quyền ghi vào thư mục này. Nhấn “Chọn nơi lưu” và chọn thư mục bạn có quyền ghi, ví dụ Videos.",
        ),
        ErrorKind::AlreadyExists => AppError::new(
            "export_exists",
            "Tệp đã tồn tại. Hãy chọn tên khác để không ghi đè.",
        ),
        ErrorKind::NotFound | ErrorKind::NotADirectory => AppError::new(
            "export_directory",
            "Không tìm thấy thư mục xuất. Nhấn “Chọn nơi lưu” để chọn thư mục khác.",
        ),
        _ => error(format!("Không thể lưu video: {err}")),
    }
}

/// Probe the same directory and file type as the actual encoder. Do not reserve
/// the user's filename or keep a temporary file around while a job is queued.
pub fn preflight_output(dest: &Path) -> Result<(), AppError> {
    temporary_output(dest)?.close().map_err(destination_error)
}

/// Resolve an explicitly entered file path or name a new MP4 in an existing
/// directory. Never create a directory or use the desktop app's working dir.
pub fn prepare_destination(path: &Path, project_title: &str) -> Result<PathBuf, AppError> {
    if !path.is_absolute() {
        return Err(AppError::validation(
            "Nhấn “Chọn nơi lưu” hoặc nhập đường dẫn đầy đủ đến thư mục hay tệp .mp4.",
        ));
    }
    let directory = match fs::metadata(path) {
        Ok(info) => info.is_dir(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => return Err(destination_error(err)),
    };
    if !directory {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
        {
            return Err(AppError::validation(
                "Chọn một thư mục đã có hoặc nhập đường dẫn đến tệp có đuôi .mp4.",
            ));
        }
        preflight_output(path)?;
        return Ok(path.to_owned());
    }

    let stem = output_stem(project_title);
    for number in 1..=1_000 {
        let name = if number == 1 {
            format!("{stem}.mp4")
        } else {
            format!("{stem} ({number}).mp4")
        };
        let candidate = path.join(name);
        match preflight_output(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.code == "export_exists" => continue,
            Err(err) => return Err(err),
        }
    }
    Err(AppError::new(
        "export_exists",
        "Không tìm được tên tệp chưa dùng. Nhấn “Chọn nơi lưu” để đặt tên cho video.",
    ))
}

fn output_stem(title: &str) -> String {
    // Keep the Unicode name recognizable without trusting it as a path.
    let sanitized: String = title
        .trim()
        .chars()
        .take(96)
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let stem = sanitized.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            device.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    if stem.is_empty() || reserved {
        "FC Studio".into()
    } else {
        stem.into()
    }
}

pub(super) fn temporary_output(dest: &Path) -> Result<tempfile::TempPath, AppError> {
    match fs::symlink_metadata(dest) {
        Ok(_) => return Err(destination_error(std::io::ErrorKind::AlreadyExists.into())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(destination_error(err)),
    }
    if !dest
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
    {
        return Err(AppError::validation("Tên tệp xuất phải có đuôi .mp4."));
    }
    let directory = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(tempfile::Builder::new()
        .prefix(".fc-export-")
        .suffix(".mp4")
        .tempfile_in(directory)
        .map_err(destination_error)?
        .into_temp_path())
}

pub(crate) enum AudioSource<'a> {
    Original(&'a str),
    DjPcm(&'a Path),
}

pub fn encode(
    encoders: &Encoders,
    codec: &str,
    project: &Project,
    frames: u32,
    source: Option<AudioSource<'_>>,
    output: &Path,
    cancel: &AtomicBool,
    render: impl FnOnce(Box<dyn Write + Send>) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let config = &project.export_config;
    let (w, h) = dimensions(config);
    let mut cmd = command(&encoders.sidecar);
    cmd.args([
        "-y",
        "-f",
        "rawvideo",
        "-pixel_format",
        "nv12",
        "-video_size",
        &format!("{w}x{h}"),
        "-framerate",
        &config.fps.to_string(),
        "-i",
        "pipe:0",
    ]);
    if let Some(audio) = source.filter(|_| config.include_audio) {
        let mut filters = Vec::new();
        match audio {
            AudioSource::DjPcm(pcm) => {
                cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"]).arg(pcm);
            }
            AudioSource::Original(source) => {
                let audio_path = if is_url(source) {
                    source.into()
                } else {
                    fs::canonicalize(source)
                        .map_err(error)?
                        .to_string_lossy()
                        .into_owned()
                };
                cmd.args(["-i", &audio_path]);
                filters.push("aresample=48000".to_string());
                let settings = &project.audio_settings;
                if settings.eq_enabled && settings.eq_mode != EqApplicationMode::Track {
                    for b in settings.eq_bands.iter().filter(|b| b.enabled) {
                        filters.push(format!(
                            "equalizer=f={}:t=q:w={}:g={}",
                            b.frequency_hz, b.q, b.gain_db
                        ));
                    }
                }
                filters.push(format!("volume={}dB", settings.master_gain_db));
            }
        }
        cmd.args(["-map", "0:v:0", "-map", "1:a:0"]);
        filters.push(format!(
            "apad,atrim=end_sample={}",
            (u64::from(frames) * 48000 + u64::from(config.fps / 2)) / u64::from(config.fps)
        ));
        cmd.args(["-af", &filters.join(",")]);
        if config.lossless_audio {
            cmd.args(["-c:a", "alac"]);
        } else {
            cmd.args(["-c:a", "aac", "-b:a", "320k"]);
        }
    } else {
        cmd.args(["-map", "0:v:0", "-an"]);
    }

    let metadata = if codec == "hevc_nvenc" {
        "hevc_metadata"
    } else {
        "h264_metadata"
    };
    let bsf=format!("{metadata}=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0");
    if codec == "libx264" {
        cmd.args(["-preset", "veryfast"]);
    }
    cmd.args([
        "-c:v",
        codec,
        "-bsf:v",
        &bsf,
        "-b:v",
        &format!("{}k", config.bitrate_kbps),
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-color_range",
        "tv",
        "-movflags",
        "+faststart+write_colr",
        "-f",
        "mp4",
    ])
    .arg(output)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    let (mut child, pipe) = spawn_encoder(cmd)?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| error("missing encoder stderr"))?;
    let aborted = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let diagnostics = scope.spawn(move || {
            let mut tail = Vec::new();
            let mut chunk = [0; 2048];
            while let Ok(n) = stderr.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                tail.extend_from_slice(&chunk[..n]);
                if tail.len() > 8192 {
                    tail.drain(..tail.len() - 8192);
                }
            }
            String::from_utf8_lossy(&tail).into_owned()
        });

        let monitor = scope.spawn(|| wait_child(&mut child, cancel, &aborted));
        let result = render(pipe);
        aborted.store(result.is_err(), Ordering::Release);
        let status = monitor
            .join()
            .map_err(|_| error("encoder monitor stopped"))??;
        let message = diagnostics
            .join()
            .map_err(|_| error("encoder diagnostics stopped"))?;
        check_cancel(cancel)?;
        if !status.success() && !message.trim().is_empty() {
            return Err(error(message));
        }
        result?;
        if !status.success() {
            return Err(error(status));
        }
        Ok(())
    })
}

fn spawn_encoder(mut cmd: Command) -> Result<(Child, Box<dyn Write + Send>), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::Pipes::CreatePipe;
        let (mut read, mut write) = (std::ptr::null_mut(), std::ptr::null_mut());
        // Each handle is transferred exactly once. Only the reader is inherited by FFmpeg.
        let (reader, writer) = unsafe {
            if CreatePipe(&mut read, &mut write, std::ptr::null(), 1024 * 1024) == 0 {
                return Err(error(std::io::Error::last_os_error()));
            }
            (
                OwnedHandle::from_raw_handle(read),
                fs::File::from_raw_handle(write),
            )
        };
        let child = cmd.stdin(Stdio::from(reader)).spawn().map_err(error)?;
        Ok((child, Box::new(writer)))
    }
    #[cfg(not(windows))]
    {
        let mut child = cmd.stdin(Stdio::piped()).spawn().map_err(error)?;
        let pipe = child
            .stdin
            .take()
            .ok_or_else(|| error("missing encoder stdin"))?;
        Ok((child, Box::new(pipe)))
    }
}
fn wait_child(
    child: &mut Child,
    cancel: &AtomicBool,
    abort: &AtomicBool,
) -> Result<std::process::ExitStatus, AppError> {
    loop {
        if cancel.load(Ordering::Acquire) || abort.load(Ordering::Acquire) {
            let _ = child.kill();
            return child.wait().map_err(error);
        }
        if let Some(status) = child.try_wait().map_err(error)? {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod output_tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn permission_error_offers_save_as_not_elevation() {
        #[cfg(windows)]
        let denied = Error::from_raw_os_error(5); // ERROR_ACCESS_DENIED
        #[cfg(not(windows))]
        let denied = Error::from(ErrorKind::PermissionDenied);
        for err in [denied, Error::from(ErrorKind::ReadOnlyFilesystem)] {
            let result = destination_error(err);
            assert_eq!(result.code, "export_permission");
            assert!(result.message.contains("Chọn nơi lưu"));
        }
    }

    #[test]
    fn destination_folder_uses_a_safe_title_and_a_unique_name() {
        let root = tempfile::tempdir().unwrap();
        let capture = root.path().join("Captures");
        fs::create_dir(&capture).unwrap();
        let title = "Nhạc: chill/đêm";
        let dest = prepare_destination(&capture, title).unwrap();
        assert_eq!(dest, capture.join("Nhạc_ chill_đêm.mp4"));
        assert_eq!(capture.read_dir().unwrap().count(), 0);
        fs::write(&dest, b"original").unwrap();
        assert_eq!(
            prepare_destination(&capture, title).unwrap(),
            capture.join("Nhạc_ chill_đêm (2).mp4")
        );
        assert_eq!(
            prepare_destination(&dest, title).unwrap_err().code,
            "export_exists"
        );
        assert_eq!(fs::read(&dest).unwrap(), b"original");
        assert_eq!(capture.read_dir().unwrap().count(), 1);
        for invalid in ["", "...", "NUL", "COM¹.mp4", "Lpt3 "] {
            assert_eq!(
                prepare_destination(&capture, invalid).unwrap(),
                capture.join("FC Studio.mp4")
            );
        }
        let missing = root.path().join("does-not-exist");
        assert!(prepare_destination(&missing, title).is_err());
        assert!(!missing.exists());
        assert!(prepare_destination(Path::new("relative.mp4"), title).is_err());
    }

    #[test]
    fn destination_probe_preserves_existing_files_and_leaves_no_output() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("Bản nhạc.MP4");
        preflight_output(&dest).unwrap();
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        assert!(preflight_output(dir.path()).is_err());
        assert!(preflight_output(&dir.path().join("not-video.wav")).is_err());
        assert_eq!(
            preflight_output(&dir.path().join("missing/video.mp4"))
                .unwrap_err()
                .code,
            "export_directory"
        );

        let rendering = temporary_output(&dest).unwrap();
        fs::write(&dest, b"existing").unwrap();
        assert_eq!(preflight_output(&dest).unwrap_err().code, "export_exists");
        let race = rendering.persist_noclobber(&dest).unwrap_err();
        assert_eq!(destination_error(race.error).code, "export_exists");
        assert_eq!(fs::read(&dest).unwrap(), b"existing");
    }
}
