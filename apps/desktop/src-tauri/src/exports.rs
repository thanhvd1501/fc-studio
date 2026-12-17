use project_schema::{AppError, ExportConfig, LayerKind, Project};
use std::{
    collections::VecDeque,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{
    ipc::{Channel, InvokeResponseBody, IpcResponse},
    State,
};
use video_exporter::{export, Encoders};

#[derive(specta::Type)]
#[specta(type = specta_typescript::Unknown)]
pub struct ExportPacket(Vec<u8>);
impl IpcResponse for ExportPacket {
    fn body(self) -> tauri::Result<InvokeResponseBody> {
        Ok(self.0.into())
    }
}

struct Job {
    id: u32,
    project: Project,
    config: ExportConfig,
    cancel: Arc<AtomicBool>,
    events: Channel<ExportPacket>,
}
#[derive(Default)]
struct Jobs {
    pending: VecDeque<Job>,
    running: Option<(u32, Arc<AtomicBool>)>,
    closed: bool,
}
type Shared = Arc<(Mutex<Jobs>, Condvar)>;
pub struct RenderQueue {
    jobs: Shared,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    next: AtomicU32,
}
fn event(job: &Job, state: u8, percent: f32, fps: f32, message: &str) {
    let mut bytes = Vec::with_capacity(13 + message.len());
    bytes.push(state);
    bytes.extend(job.id.to_le_bytes());
    bytes.extend(percent.to_le_bytes());
    bytes.extend(fps.to_le_bytes());
    bytes.extend(message.bytes());
    let _ = job.events.send(ExportPacket(bytes));
}

impl RenderQueue {
    pub fn new() -> Self {
        let jobs = Shared::default();
        let shared = jobs.clone();
        let worker = std::thread::spawn(move || {
            let mut encoders = Encoders::detect();
            loop {
                let job = {
                    let (lock, wake) = &*shared;
                    let Ok(guard) = lock.lock() else { return };
                    let Ok(mut guard) =
                        wake.wait_while(guard, |jobs| jobs.pending.is_empty() && !jobs.closed)
                    else {
                        return;
                    };
                    if guard.closed {
                        return;
                    }
                    let Some(job) = guard.pending.pop_front() else {
                        continue;
                    };
                    guard.running = Some((job.id, job.cancel.clone()));
                    job
                };
                let started = Instant::now();
                let mut last = None;
                let result = if job.cancel.load(Ordering::Acquire) {
                    Err(AppError::new("cancelled", "Export cancelled"))
                } else {
                    if encoders.is_err() {
                        encoders = Encoders::detect();
                    }
                    event(&job, 1, 0.0, 0.0, "");
                    encoders.as_ref().map_err(Clone::clone).and_then(|enc| {
                        export(
                            job.project.clone(),
                            job.config.clone(),
                            enc,
                            &job.cancel,
                            |frame, total| {
                                if last.is_none_or(|t: Instant| {
                                    t.elapsed() >= Duration::from_millis(125)
                                }) {
                                    event(
                                        &job,
                                        1,
                                        100.0 * frame as f32 / total as f32,
                                        frame as f32 / started.elapsed().as_secs_f32(),
                                        "",
                                    );
                                    last = Some(Instant::now());
                                }
                            },
                        )
                    })
                };
                match result {
                    Ok(()) => event(&job, 2, 100.0, 0.0, ""),
                    Err(e) => event(
                        &job,
                        if e.code == "cancelled" { 3 } else { 4 },
                        0.0,
                        0.0,
                        &e.message,
                    ),
                }
                if let Ok(mut guard) = shared.0.lock() {
                    guard.running = None;
                }
            }
        });
        Self {
            jobs,
            worker: Mutex::new(Some(worker)),
            next: AtomicU32::new(1),
        }
    }

    pub fn shutdown(&self) {
        let (lock, wake) = &*self.jobs;
        if let Ok(mut jobs) = lock.lock() {
            jobs.closed = true;
            if let Some((_, token)) = &jobs.running {
                token.store(true, Ordering::Release);
            }
            jobs.pending.clear();
            wake.notify_one();
        }
        if let Ok(mut worker) = self.worker.lock() {
            if let Some(worker) = worker.take() {
                let _ = worker.join();
            }
        }
    }
}
impl Drop for RenderQueue {
    fn drop(&mut self) {
        self.shutdown();
    }
}
#[tauri::command]
#[specta::specta]
pub async fn enqueue_export(
    project: Project,
    config: ExportConfig,
    events: Channel<ExportPacket>,
    queue: State<'_, RenderQueue>,
) -> Result<u32, AppError> {
    project.validate()?;
    let dest = video_exporter::prepare_destination(
        Path::new(config.output_path.as_deref().unwrap_or_default()),
        &project.name,
    )?;
    let mut config = config;
    config.output_path = Some(dest.to_string_lossy().into_owned());
    let id = queue.next.fetch_add(1, Ordering::Relaxed);
    let cancel = Arc::new(AtomicBool::new(false));
    let (lock, wake) = &*queue.jobs;
    let mut jobs = lock
        .lock()
        .map_err(|_| AppError::new("queue", "queue unavailable"))?;
    if jobs.closed || jobs.pending.len() >= 32 {
        return Err(AppError::new("queue", "export queue is full or closed"));
    }
    let job = Job {
        id,
        project,
        config,
        cancel,
        events,
    };
    // The same ordered channel carries the resolved path before any progress.
    event(
        &job,
        0,
        0.0,
        0.0,
        job.config.output_path.as_deref().unwrap_or_default(),
    );
    jobs.pending.push_back(job);
    wake.notify_one();
    Ok(id)
}

#[tauri::command]
#[specta::specta]
pub fn cancel_export(id: u32, queue: State<'_, RenderQueue>) -> Result<(), AppError> {
    let mut jobs = queue
        .jobs
        .0
        .lock()
        .map_err(|_| AppError::new("queue", "queue unavailable"))?;
    if let Some(i) = jobs.pending.iter().position(|job| job.id == id) {
        if let Some(job) = jobs.pending.remove(i) {
            drop(jobs);
            event(&job, 3, 0.0, 0.0, "Export cancelled");
        }
    } else if let Some((running, token)) = &jobs.running {
        if *running == id {
            token.store(true, Ordering::Release);
        }
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn load_export_project(path: String) -> Result<Project, AppError> {
    let path = std::fs::canonicalize(path).map_err(|e| AppError::new("project", e.to_string()))?;
    let mut project = Project::from_json(
        &std::fs::read_to_string(&path).map_err(|e| AppError::new("project", e.to_string()))?,
    )?;
    let base = path
        .parent()
        .ok_or_else(|| AppError::validation("project directory missing"))?;
    let resolve_path = |s: &mut String| {
        if !s.starts_with("https://")
            && !s.starts_with("http://")
            && !s.starts_with(render_engine::media::image_cache::BUILTIN_SCENE_IMAGE_PREFIX)
            && !s.starts_with(render_engine::media::video::BUILTIN_LOOP_PREFIX)
            && Path::new(s).is_relative()
        {
            *s = base.join(&*s).to_string_lossy().into_owned();
        }
    };
    let resolve = |source: &mut Option<String>| {
        if let Some(s) = source {
            resolve_path(s);
        }
    };
    for font in &mut project.lyric_document.settings.font_files { if Path::new(font).is_relative() { *font = base.join(&*font).to_string_lossy().into_owned(); } }
    for asset in [&mut project.stems, &mut project.depth_map].into_iter().flatten() {
        for entry in [&mut asset.source, &mut asset.path] {
            if !entry.starts_with("https://") && !entry.starts_with("http://") && Path::new(entry).is_relative() {
                *entry = base.join(&*entry).to_string_lossy().into_owned();
            }
        }
    }
    resolve(&mut project.audio_settings.track);
    resolve(&mut project.quick_metadata.background_media);
    for video in [
        &mut project.quick_metadata.loop_background,
        &mut project.quick_metadata.loop_overlay,
    ]
    .into_iter()
    .flatten()
    {
        resolve_path(&mut video.source);
    }
    if let Some(image) = &mut project.quick_metadata.center_image {
        resolve_path(&mut image.source);
    }
    for layer in project.compositions.iter_mut().flat_map(|c| &mut c.layers) {
        if matches!(layer.kind, LayerKind::Image | LayerKind::Video) {
            resolve(&mut layer.source_id);
        }
    }
    resolve(&mut project.export_config.output_path);
    Ok(project)
}

#[cfg(test)]
#[path = "queue_smoke.rs"]
mod queue_smoke;
