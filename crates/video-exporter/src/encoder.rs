use super::*;
use render_engine::media::FfmpegSidecar;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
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
pub fn temporary_output(dest: &Path) -> Result<tempfile::TempPath, AppError> {
    if dest.exists() {
        return Err(error("output already exists"));
    }
    let directory = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(tempfile::Builder::new()
        .prefix(".fc-export-")
        .suffix(".mp4")
        .tempfile_in(directory)
        .map_err(error)?
        .into_temp_path())
}
pub fn encode(
    encoders: &Encoders,
    codec: &str,
    project: &Project,
    frames: u32,
    source: Option<&str>,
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
        let audio_path = if is_url(audio) {
            audio.into()
        } else {
            fs::canonicalize(audio)
                .map_err(error)?
                .to_string_lossy()
                .into_owned()
        };
        cmd.args(["-i", &audio_path, "-map", "0:v:0", "-map", "1:a:0"]);
        let mut filters = vec!["aresample=48000".to_string()];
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
