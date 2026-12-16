use project_schema::AppError;

#[derive(Clone, Copy)]
enum MediaKind {
    Image,
    Audio,
}

impl MediaKind {
    fn error(self, message: impl Into<String>) -> AppError {
        let code = match self {
            Self::Image => "image_dialog",
            Self::Audio => "audio_dialog",
        };
        AppError::new(code, message.into())
    }

    #[cfg(any(windows, test))]
    fn validate(self, path: &str) -> Result<(), AppError> {
        let extension = std::path::Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match (self, extension.as_str()) {
            (Self::Image, "png" | "jpg" | "jpeg" | "webp") => Ok(()),
            (Self::Audio, "mp3" | "wav" | "wave" | "flac" | "ogg") => Ok(()),
            (Self::Image, _) => Err(AppError::validation("Choose a PNG, JPEG or WebP image")),
            (Self::Audio, _) => Err(AppError::validation("Chọn tệp MP3, WAV, FLAC hoặc OGG")),
        }
    }
}

/// Pick an image path without copying the asset or granting WebView filesystem access.
#[tauri::command]
#[specta::specta]
pub async fn choose_scene_image(window: tauri::WebviewWindow) -> Result<Option<String>, AppError> {
    choose_file(window, MediaKind::Image).await
}

/// Pick a local track; cancellation never replaces the current audio.
#[tauri::command]
#[specta::specta]
pub async fn choose_audio_file(window: tauri::WebviewWindow) -> Result<Option<String>, AppError> {
    choose_file(window, MediaKind::Audio).await
}

async fn choose_file(
    window: tauri::WebviewWindow,
    kind: MediaKind,
) -> Result<Option<String>, AppError> {
    #[cfg(windows)]
    {
        let (result, mut receiver) = tauri::async_runtime::channel(1);
        let owner = window.clone();
        window
            .run_on_main_thread(move || {
                let value = owner
                    .hwnd()
                    .map_err(|e| kind.error(e.to_string()))
                    .and_then(|hwnd| open_file_dialog(hwnd.0 as _, kind));
                let _ = result.try_send(value);
            })
            .map_err(|e| kind.error(e.to_string()))?;
        receiver
            .recv()
            .await
            .ok_or_else(|| kind.error("The file picker closed unexpectedly"))?
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Err(kind.error("Use a file path on this platform"))
    }
}

#[cfg(windows)]
fn open_file_dialog(
    owner: windows_sys::Win32::Foundation::HWND,
    kind: MediaKind,
) -> Result<Option<String>, AppError> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
        OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let (filter, title) = match kind {
        MediaKind::Image => (
            "Ảnh (PNG, JPEG, WebP)\0*.png;*.jpg;*.jpeg;*.webp\0\0",
            "Chọn ảnh nền\0",
        ),
        MediaKind::Audio => (
            "Âm thanh (MP3, WAV, FLAC, OGG)\0*.mp3;*.wav;*.wave;*.flac;*.ogg\0\0",
            "Chọn tệp âm thanh\0",
        ),
    };
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().collect();
    let mut path = vec![0u16; 32768];
    // The dialog is modal and all referenced buffers outlive the Win32 call.
    let mut request: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    request.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    request.hwndOwner = owner;
    request.lpstrFilter = filter.as_ptr();
    request.nFilterIndex = 1;
    request.lpstrFile = path.as_mut_ptr();
    request.nMaxFile = path.len() as u32;
    request.lpstrTitle = title.as_ptr();
    request.Flags =
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
    if unsafe { GetOpenFileNameW(&mut request) } == 0 {
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            return Ok(None);
        }
        return Err(kind.error(format!("Windows file picker: {code:#x}")));
    }

    let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    let chosen = String::from_utf16(&path[..end])
        .map_err(|_| AppError::validation("Invalid Unicode in file path"))?;
    kind.validate(&chosen)?;
    Ok(Some(chosen))
}

#[cfg(test)]
mod tests {
    use super::MediaKind;

    #[test]
    fn audio_and_image_dialogs_accept_only_the_expected_file_types() {
        for name in [
            "Tình ca.MP3",
            "Ký ức.Wav",
            "track.wave",
            "beat.flac",
            "mix.ogg",
        ] {
            assert!(MediaKind::Audio.validate(name).is_ok());
            assert!(MediaKind::Image.validate(name).is_err());
        }
        for name in ["cover.JPG", "art.jpeg", "background.webp", "poster.PNG"] {
            assert!(MediaKind::Image.validate(name).is_ok());
            assert!(MediaKind::Audio.validate(name).is_err());
        }
        for name in ["", "Downloads", "track.mp3.exe"] {
            assert!(MediaKind::Audio.validate(name).is_err());
        }
    }
}
