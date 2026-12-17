//! Deterministic headless rendering and FFmpeg sidecar video export.
pub use render_engine::{graph::plan_frame, FrameInputs, RenderGraph};
mod encoder;
mod gpu;
mod media;
pub use encoder::{preflight_output, prepare_destination, Encoders};
use project_schema::*;
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
    sync::atomic::{AtomicBool, Ordering},
};

fn error(message: impl std::fmt::Display) -> AppError {
    AppError::new("video_export", message.to_string())
}
fn check_cancel(cancel: &AtomicBool) -> Result<(), AppError> {
    if cancel.load(Ordering::Acquire) {
        Err(AppError::new("cancelled", "Export cancelled"))
    } else {
        Ok(())
    }
}
fn is_url(path: &str) -> bool {
    path.starts_with("https://") || path.starts_with("http://")
}

fn write_dj_pcm(samples: &[f32], cancel: &AtomicBool) -> Result<tempfile::TempPath, AppError> {
    let path = tempfile::Builder::new()
        .prefix("fc-dj-")
        .suffix(".f32")
        .tempfile()
        .map_err(error)?
        .into_temp_path();
    let mut file = BufWriter::new(File::create(&path).map_err(error)?);
    let mut bytes = Vec::with_capacity(16384);
    for chunk in samples.chunks(4096) {
        check_cancel(cancel)?;
        bytes.clear();
        for sample in chunk {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        file.write_all(&bytes).map_err(error)?;
    }
    file.flush().map_err(error)?;
    drop(file);
    Ok(path)
}

pub fn dimensions(config: &ExportConfig) -> (u32, u32) {
    let (w, h) = match config.resolution {
        Resolution::Hd720p => (1280, 720),
        Resolution::FullHd1080p => (1920, 1080),
        Resolution::Qhd1440p => (2560, 1440),
        Resolution::Uhd4K => (3840, 2160),
    };
    match config.aspect_ratio {
        AspectRatio::Landscape16x9 => (w, h),
        AspectRatio::Portrait9x16 => (h, w),
        AspectRatio::Square1x1 => (h, h),
    }
}

pub fn export(
    mut project: Project,
    config: ExportConfig,
    encoders: &Encoders,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u32, u32),
) -> Result<(), AppError> {
    project.validate()?;
    check_cancel(cancel)?;
    if !(1..=240).contains(&config.fps) || config.bitrate_kbps == 0 {
        return Err(error("invalid export fps (1–240) or bitrate"));
    }
    let dest = config
        .output_path
        .clone()
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| error("missing output path"))?;
    let dest = Path::new(&dest);
    let output = encoder::temporary_output(dest)?;
    let codec = encoders.select(&config)?;
    let size = dimensions(&config);
    let main = project
        .compositions
        .iter_mut()
        .find(|c| c.id == project.main_composition_id)
        .ok_or_else(|| error("missing main composition"))?;
    main.frame_rate = config.fps as f32;
    (main.width, main.height) = size;
    let duration = main.duration_ms;
    let frames =
        u32::try_from(u64::from(duration) * u64::from(config.fps) / 1000).map_err(error)?;
    if frames == 0 {
        return Err(error("composition is shorter than one output frame"));
    }
    project.export_config = config;
    let audio = &project.audio_settings;
    let prepared = audio
        .track
        .as_deref()
        .filter(|_| audio.enabled)
        .map(|path| {
            let track = if is_url(path) {
                audio_engine::load_url(path)?
            } else {
                audio_engine::load_file(path)?
            };
            if let Some(dj) = audio_engine::dj::prepare(track.audio.samples(), audio, || cancel.load(Ordering::Acquire))? {
                let pcm = if project.export_config.include_audio {
                    Some(write_dj_pcm(&dj.samples, cancel)?)
                } else { None };
                Ok::<_, AppError>((track.source, dj.spectrum, pcm))
            } else {
                let prepared = audio_engine::PreparedTrack::new(track, audio)?;
                Ok((prepared.track.source, Arc::new(prepared.frame_table), None))
            }
        })
        .transpose()?;
    check_cancel(cancel)?;
    let mut gpu = gpu::Gpu::new(size)?;
    let mut media = media::Sources::open(&mut project, &encoders.sidecar, &gpu, duration, cancel)?;
    encoder::encode(
        encoders,
        codec,
        &project,
        frames,
        prepared.as_ref().map(|(source, _, pcm)| match pcm {
            Some(pcm) => encoder::AudioSource::DjPcm(pcm),
            None => encoder::AudioSource::Original(source.as_str()),
        }),
        &output,
        cancel,
        |pipe| {
            gpu.stream(
                pipe,
                &project,
                prepared.as_ref().map(|p| p.1.as_ref()),
                &mut media,
                frames,
                cancel,
                |i| progress(i, frames),
            )
        },
    )?;
    check_cancel(cancel)?;
    output
        .persist_noclobber(dest)
        .map_err(|err| encoder::destination_error(err.error))
}
