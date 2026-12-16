//! Directory watcher for live render-graph shader sources.
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

pub struct ShaderWatcher {
    events: Receiver<PathBuf>,
    _watcher: RecommendedWatcher,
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

        Ok(Self {
            events: rx,
            _watcher: watcher,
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
