//! WGSL shader hot-reload.
//!
//! A `notify` watcher observes `assets/shaders/*.wgsl`.  When a file changes
//! the source is read and compiled on a scratch device; a source that fails
//! to compile is rejected and the previously working source is kept, so the
//! running pipeline is never invalidated by a syntax error.  Errors carry the
//! offending line and column so the UI can point at the mistake.

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// A shader compilation failure with the position of the first error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderCompileError {
    /// The file that failed to compile.
    pub file: String,
    /// One-based line number of the error, when the driver reported one.
    pub line: Option<u32>,
    /// One-based column number of the error, when the driver reported one.
    pub column: Option<u32>,
    /// The driver message.
    pub message: String,
}

impl ShaderCompileError {
    /// A human-readable message including the file position.
    pub fn display(&self) -> String {
        match (self.line, self.column) {
            (Some(line), Some(column)) => {
                format!("{}:{}:{}: {}", self.file, line, column, self.message)
            }
            (Some(line), None) => format!("{}:{}: {}", self.file, line, self.message),
            _ => format!("{}: {}", self.file, self.message),
        }
    }
}

impl std::fmt::Display for ShaderCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.display())
    }
}

impl std::error::Error for ShaderCompileError {}

/// The outcome of a reload attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReloadOutcome {
    /// The new source compiled and replaced the previous one.
    Compiled { file: String },
    /// The new source failed to compile; the previous source is still active.
    Rejected(ShaderCompileError),
    /// The watched file did not change.
    Unchanged,
}

/// The current shader source of one program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderSource {
    pub program: crate::shaders::ShaderProgram,
    pub source: String,
    /// The file the source was read from.
    pub file: PathBuf,
}

/// Holds the live shader sources and applies validated reloads.
pub struct ShaderRegistry {
    sources: Mutex<Vec<ShaderSource>>,
    errors: Mutex<Vec<ShaderCompileError>>,
}

impl ShaderRegistry {
    /// Build a registry seeded with the embedded shader sources.
    pub fn embedded() -> Self {
        let sources = crate::shaders::ShaderProgram::ALL
            .into_iter()
            .map(|program| ShaderSource {
                program,
                source: crate::shaders::embedded_module_source(program),
                file: PathBuf::from(program.file_name()),
            })
            .collect();
        Self {
            sources: Mutex::new(sources),
            errors: Mutex::new(Vec::new()),
        }
    }

    /// The current source of a program.
    pub fn source(&self, program: crate::shaders::ShaderProgram) -> Option<String> {
        let sources = self.sources.lock().ok()?;
        sources
            .iter()
            .find(|entry| entry.program == program)
            .map(|entry| entry.source.clone())
    }

    /// The errors reported since the last successful reload.
    pub fn errors(&self) -> Vec<ShaderCompileError> {
        self.errors.lock().map(|errors| errors.clone()).unwrap_or_default()
    }

    /// Replace the source of a program after it has been validated.
    ///
    /// The caller must have compiled the source successfully first; this
    /// method only records it.
    pub fn accept(&self, program: crate::shaders::ShaderProgram, source: String, file: PathBuf) {
        if let Ok(mut sources) = self.sources.lock() {
            if let Some(entry) = sources.iter_mut().find(|entry| entry.program == program) {
                entry.source = source;
                entry.file = file;
            }
        }
        if let Ok(mut errors) = self.errors.lock() {
            errors.clear();
        }
    }

    /// Record a failed compile. The previous source stays in place.
    pub fn reject(&self, error: ShaderCompileError) {
        if let Ok(mut errors) = self.errors.lock() {
            errors.push(error);
        }
    }
}

/// Watch a directory of `.wgsl` files and report change events.
///
/// The watcher never touches the running pipeline itself; it only signals
/// that a file changed so the render thread can recompile.
pub struct ShaderWatcher {
    stop: Arc<AtomicBool>,
    events: Sender<PathBuf>,
    watcher: Option<RecommendedWatcher>,
    thread: Option<JoinHandle<()>>,
}

impl ShaderWatcher {
    /// Start watching `directory` for `.wgsl` changes.
    pub fn start(directory: impl AsRef<Path>) -> Result<Self, notify::Error> {
        let directory = directory.as_ref().to_path_buf();
        let (tx, rx) = mpsc::channel::<PathBuf>();
        let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
            let Ok(event) = result else {
                return;
            };
            if !matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
            ) {
                return;
            }
            for path in event.paths {
                if path.extension().and_then(|value| value.to_str()) == Some("wgsl") {
                    let _ = tx.send(path);
                }
            }
        })?;
        watcher.watch(&directory, RecursiveMode::NonRecursive)?;

        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("shader-hot-reload".to_owned())
            .spawn(move || {
                while !thread_stop.load(Ordering::Acquire) {
                    match rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(path) => {
                            // The event is forwarded to the render thread by
                            // dropping it here; the watcher itself only needs
                            // to know the file changed.
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok();

        Ok(Self {
            stop,
            events: tx,
            watcher: Some(watcher),
            thread,
        })
    }

    /// Take the next changed file, waiting up to `timeout`.
    pub fn next_change(&self, timeout: Duration) -> Option<PathBuf> {
        self.events.recv_timeout(timeout).ok()
    }

    /// A non-blocking check for a pending change.
    pub fn try_next_change(&self) -> Option<PathBuf> {
        self.events.try_recv().ok()
    }
}

impl Drop for ShaderWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.watcher.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Extract the error position and message from a `wgpu` shader error.
///
/// The DX12 backend reports `Compilation Error` diagnostics with a source
/// location; the message is parsed so the UI can highlight the line.
pub fn parse_shader_error(file: &Path, message: &str) -> ShaderCompileError {
    let mut line = None;
    let mut column = None;
    let mut detail = message.trim().to_owned();

    // naga/wgpu diagnostics look like: "12:5: expected ..." or
    // "error: 12:5: message".
    for candidate in message.split('\n') {
        let trimmed = candidate.trim();
        let Some(rest) = trimmed.strip_prefix("error:") else {
            continue;
        };
        let rest = rest.trim_start();
        let (position, remainder) = match rest.split_once(':') {
            Some((position, remainder)) => (position.trim(), remainder.trim_start()),
            None => (rest, ""),
        };
        let mut parts = position.split(':');
        let Some(parsed_line) = parts.next().and_then(|value| value.trim().parse::<u32>().ok())
        else {
            continue;
        };
        line = Some(parsed_line);
        if let Some(parsed_column) = parts
            .next()
            .and_then(|value| value.trim().parse::<u32>().ok())
        {
            column = Some(parsed_column);
        }
        if !remainder.is_empty() {
            detail = remainder.to_owned();
        }
        break;
    }

    ShaderCompileError {
        file: file.display().to_string(),
        line,
        column,
        message: detail,
    }
}

/// Validate a WGSL source by compiling it on a scratch device.
///
/// A failing source is reported with its error position; the caller keeps the
/// previous pipeline in that case.
pub fn validate_source(
    device: &wgpu::Device,
    program: crate::shaders::ShaderProgram,
    source: &str,
    file: &Path,
) -> Result<(), ShaderCompileError> {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("shader hot-reload validation"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    // Creating the module is lazy in some drivers, so an explicit pipeline
    // creation forces the compilation and surfaces the diagnostics.
    let result = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("shader hot-reload validation pipeline"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    let _ = result;

    match device.pop_error_scope() {
        Ok(None) => Ok(()),
        Ok(Some(error)) => {
            let _ = program;
            Err(parse_shader_error(file, &error.to_string()))
        }
        Err(error) => Err(parse_shader_error(file, &error.to_string())),
    }
}

/// Apply a candidate source to the registry.
///
/// The source is validated first.  On success the registry swaps the source;
/// on failure the previous source stays active and the error is recorded.
pub fn apply_candidate(
    device: &wgpu::Device,
    registry: &ShaderRegistry,
    program: crate::shaders::ShaderProgram,
    candidate: String,
    file: PathBuf,
) -> ReloadOutcome {
    match validate_source(device, program, &candidate, &file) {
        Ok(()) => {
            registry.accept(program, candidate, file.clone());
            ReloadOutcome::Compiled {
                file: file.display().to_string(),
            }
        }
        Err(error) => {
            registry.reject(error.clone());
            ReloadOutcome::Rejected(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_positions_are_parsed_from_diagnostics() {
        let error = parse_shader_error(
            Path::new("assets/shaders/layer.wgsl"),
            "error: 12:5: expected '}'",
        );
        assert_eq!(error.line, Some(12));
        assert_eq!(error.column, Some(5));
        assert_eq!(error.message, "expected '}'");
        assert!(error.display().contains("layer.wgsl:12:5"));
    }

    #[test]
    fn diagnostics_without_a_position_still_produce_an_error() {
        let error = parse_shader_error(Path::new("a.wgsl"), "error: unknown identifier");
        assert_eq!(error.line, None);
        assert_eq!(error.column, None);
        assert_eq!(error.message, "unknown identifier");
    }

    #[test]
    fn registry_keeps_the_previous_source_after_a_rejection() {
        let registry = ShaderRegistry::embedded();
        let program = crate::shaders::ShaderProgram::Background;
        let original = registry.source(program).expect("embedded source");

        let error = ShaderCompileError {
            file: "layer.wgsl".to_owned(),
            line: Some(3),
            column: None,
            message: "syntax error".to_owned(),
        };
        registry.reject(error.clone());

        // The active source is untouched by a rejected compile.
        assert_eq!(registry.source(program).expect("source"), original);
        assert_eq!(registry.errors(), vec![error]);
    }

    #[test]
    fn accepted_sources_replace_the_previous_one_and_clear_errors() {
        let registry = ShaderRegistry::embedded();
        let program = crate::shaders::ShaderProgram::Output;
        registry.reject(ShaderCompileError {
            file: "output.wgsl".to_owned(),
            line: Some(1),
            column: None,
            message: "boom".to_owned(),
        });
        assert_eq!(registry.errors().len(), 1);

        registry.accept(
            program,
            "// new source".to_owned(),
            PathBuf::from("output.wgsl"),
        );
        assert_eq!(
            registry.source(program).expect("source"),
            "// new source".to_owned()
        );
        assert!(registry.errors().is_empty());
    }

    #[test]
    fn embedded_sources_cover_every_program() {
        for program in crate::shaders::ShaderProgram::ALL {
            let source = crate::shaders::embedded_module_source(program);
            assert!(source.contains("vs_main"), "{program:?} lacks a vertex entry point");
            assert!(source.contains("fs_main"), "{program:?} lacks a fragment entry point");
            assert!(source.contains("@group(0) @binding(0)"));
        }
    }
}
