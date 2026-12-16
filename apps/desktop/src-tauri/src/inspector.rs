use crate::editor::EditorState;
use project_schema::{AppError, CommandStack, CommandStackState, DerivedAsset, Project};
use std::{io::Write, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Default)]
pub struct Journal(Mutex<(CommandStack, Project)>);
fn io(e: impl std::fmt::Display) -> AppError {
    AppError::new("autosave", e.to_string())
}
fn recovery(app: &AppHandle) -> Result<PathBuf, AppError> {
    let dir = app.path().app_local_data_dir().map_err(io)?;
    std::fs::create_dir_all(&dir).map_err(io)?;
    Ok(dir.join("autosave.mvproj"))
}
fn save(path: &std::path::Path, p: &Project) -> Result<(), AppError> {
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| io("Missing directory"))?)
            .map_err(io)?;
    temp.write_all(p.to_json()?.as_bytes()).map_err(io)?;
    temp.as_file().sync_all().map_err(io)?;
    temp.persist(path).map_err(io)?;
    Ok(())
}
#[tauri::command]
#[specta::specta]
pub fn recover_project(app: AppHandle) -> Result<Project, AppError> {
    Project::from_json(&std::fs::read_to_string(recovery(&app)?).map_err(io)?)
}
#[tauri::command]
#[specta::specta]
pub fn validate_code(shader: bool, code: String) -> Result<(), AppError> {
    if shader {
        use render_engine::shaders::*;
        if code.len() > 65536 {
            return Err(AppError::validation("Shader exceeds 64 KiB"));
        }
        let source = assemble_source(ShaderProgram::Layer, &code);
        script_runtime::validate_shader(&source).map_err(|e| {
            AppError::new(
                "wgsl",
                format!(
                    "Layer starts at line {}\n{}",
                    source[..source.len() - code.len()].lines().count() + 1,
                    e.message
                ),
            )
        })
    } else {
        script_runtime::evaluate(&code, 0.5, 0.3, 1.).map(|_| ())
    }
}
#[tauri::command]
#[specta::specta]
pub async fn editor_commit(
    app: AppHandle,
    action: String,
    project: Option<Project>,
) -> Result<(Project, CommandStackState), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let journal = app.state::<Journal>();
        let mut lock = journal.0.lock().map_err(|_| io("Journal unavailable"))?;
        let (history, current) = &mut *lock;
        let path = recovery(&app)?;
        let mut next = current.clone();
        match action.as_str() {
            "undo" => {
                if history.undo(&mut next)?.is_none() {
                    return Ok((next, history.state()));
                }
            }
            "redo" => {
                if history.redo(&mut next)?.is_none() {
                    return Ok((next, history.state()));
                }
            }
            "edit" => {
                next = project.ok_or_else(|| io("Missing project"))?;
                next.validate()?;
                if next.layer_shader != current.layer_shader {
                    if let Some(code) = &next.layer_shader {
                        validate_code(true, code.clone())?;
                    }
                }
            }
            _ => return Err(io("Invalid action")),
        }
        let result = save(&path, &next)
            .and_then(|_| crate::editor::editor_update(next.clone(), app.state()));
        if let Err(e) = result {
            if action == "undo" {
                history.redo(&mut next)?;
            } else if action == "redo" {
                history.undo(&mut next)?;
            }
            return Err(e);
        }
        if action == "edit" {
            history.execute("Inspector", current, |p| {
                *p = next;
                Ok(())
            })?;
        } else {
            *current = next
        }
        Ok((current.clone(), history.state()))
    })
    .await
    .map_err(io)?
}
#[tauri::command]
#[specta::specta]
pub async fn analyze_media(app: AppHandle, depth: bool) -> Result<DerivedAsset, AppError> {
    let dir = app.path().app_local_data_dir().map_err(io)?.join("models");
    let (source, samples) = {
        let state = app.state::<EditorState>();
        let s = state.0.lock().map_err(|_| io("Editor unavailable"))?;
        let src = if depth {
            &s.project.quick_metadata.background_media
        } else {
            &s.project.audio_settings.track
        };
        (
            src.clone()
                .ok_or_else(|| AppError::validation("Select media first"))?,
            s.samples.clone(),
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        let progress = |name: &str, done: u32, total: u32| {
            let _ = app.emit("ai-progress", (name, done, total));
        };
        let path = if depth {
            ai_pipeline::depth(&dir, source.as_ref(), &progress)?
        } else {
            ai_pipeline::separate(&dir, &samples, &progress)?
        };
        Ok(DerivedAsset {
            source,
            path: path.to_string_lossy().into_owned(),
        })
    })
    .await
    .map_err(io)?
}
#[test]
fn autosave_replaces_snapshot() -> Result<(), AppError> {
    let dir = tempfile::tempdir().map_err(io)?;
    let path = dir.path().join("test.mvproj");
    let mut p = Project::default();
    save(&path, &p)?;
    p.name = "changed".into();
    save(&path, &p)?;
    assert_eq!(
        Project::from_json(&std::fs::read_to_string(path).map_err(io)?)?,
        p
    );
    validate_code(true, render_engine::shaders::LAYER_WGSL.to_owned())?;
    assert!(validate_code(true, "broken".into()).is_err());
    Ok(())
}
