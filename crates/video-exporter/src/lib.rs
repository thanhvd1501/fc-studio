//! Deterministic headless rendering and FFmpeg sidecar video export.
pub use render_engine::{graph::plan_frame, FrameInputs, RenderGraph};
mod encoder;
mod gpu;
mod media;
pub use encoder::{preflight_output, prepare_destination, Encoders};
use project_schema::*;
use std::{
    path::Path,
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
            let prepared = audio_engine::PreparedTrack::new(track, audio)?;
            Ok::<_, AppError>((prepared.track.source, prepared.frame_table))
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
        prepared.as_ref().map(|p| p.0.as_str()),
        &output,
        cancel,
        |pipe| {
            gpu.stream(
                pipe,
                &project,
                prepared.as_ref().map(|p| &p.1),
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
