use project_schema::AppError;
use std::sync::Mutex;
use tauri::{ipc::Channel, State};

#[derive(Clone, Default, PartialEq, serde::Serialize, specta::Type)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum PreviewState {
    #[default]
    Loading,
    Ready,
    Failed {
        message: String,
    },
}

#[derive(Default)]
struct Watch {
    state: PreviewState,
    listener: Option<Channel<PreviewState>>,
}

/// The renderer can fail before WebView2 has even loaded the page. Subscribe
/// and replay under the same lock so a newer state cannot be overtaken.
#[derive(Default)]
pub struct PreviewStatus(Mutex<Watch>);

impl PreviewStatus {
    fn subscribe(&self, events: Channel<PreviewState>) -> Result<(), AppError> {
        let mut watch = self
            .0
            .lock()
            .map_err(|_| AppError::new("preview_status", "Preview status is unavailable"))?;
        events
            .send(watch.state.clone())
            .map_err(|e| AppError::new("preview_channel", e.to_string()))?;
        watch.listener = Some(events);
        Ok(())
    }

    pub fn publish(&self, state: PreviewState) {
        let Ok(mut watch) = self.0.lock() else { return };
        if watch.state != state {
            watch.state = state;
            if let Some(listener) = &watch.listener {
                let _ = listener.send(watch.state.clone());
            }
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn watch_preview(
    events: Channel<PreviewState>,
    status: State<'_, PreviewStatus>,
) -> Result<(), AppError> {
    status.subscribe(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use tauri::ipc::InvokeResponseBody;

    fn connect(status: &PreviewStatus) -> mpsc::Receiver<String> {
        let (send, receive) = mpsc::channel();
        status
            .subscribe(Channel::new(move |body| {
                let InvokeResponseBody::Json(message) = body else {
                    panic!("invalid preview status")
                };
                send.send(message).unwrap();
                Ok(())
            }))
            .unwrap();
        receive
    }

    #[test]
    fn preview_status_replays_first_frame_and_reports_surface_recovery_once() {
        let status = PreviewStatus::default();
        let first = connect(&status);
        assert_eq!(first.try_recv().unwrap(), r#"{"state":"loading"}"#);
        status.publish(PreviewState::Ready);
        status.publish(PreviewState::Ready);
        assert_eq!(first.try_recv().unwrap(), r#"{"state":"ready"}"#);
        assert!(first.try_recv().is_err());
        let reloaded = connect(&status);
        assert_eq!(reloaded.try_recv().unwrap(), r#"{"state":"ready"}"#);
        status.publish(PreviewState::Loading);
        status.publish(PreviewState::Ready);
        assert_eq!(reloaded.try_recv().unwrap(), r#"{"state":"loading"}"#);
        assert_eq!(reloaded.try_recv().unwrap(), r#"{"state":"ready"}"#);
        assert!(first.try_recv().is_err());
    }

    #[test]
    fn preview_status_preserves_fatal_error_before_webview_mount() {
        let status = PreviewStatus::default();
        status.publish(PreviewState::Failed {
            message: "no adapter".into(),
        });
        assert_eq!(
            connect(&status).try_recv().unwrap(),
            r#"{"state":"failed","message":"no adapter"}"#
        );
    }
}
