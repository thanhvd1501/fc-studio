use project_schema::AppError;

#[derive(Clone, Copy)]
enum MediaKind {
    Image,
    LoopVideo,
    Audio,
    Font,
    Export,
    Remix,
}

impl MediaKind {
    fn error(self, message: impl Into<String>) -> AppError {
        let code = match self {
            Self::Image => "image_dialog",
            Self::LoopVideo => "video_dialog",
            Self::Audio => "audio_dialog",
            Self::Font => "font_dialog",
            Self::Export => "export_dialog",
            Self::Remix => "remix_dialog",
        };
        AppError::new(code, message.into())
    }

    fn validate(self, path: &str) -> Result<(), AppError> {
        let extension = std::path::Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match (self, extension.as_str()) {
            (Self::LoopVideo, "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi") => Ok(()),
            (Self::LoopVideo, _) => Err(AppError::validation(
                "Chọn video MP4, MOV, M4V, MKV, WebM hoặc AVI",
            )),
            (Self::Image, "png" | "jpg" | "jpeg" | "webp") => Ok(()),
            (Self::Audio, "mp3" | "wav" | "wave" | "flac" | "ogg") => Ok(()),
            (Self::Font, "ttf" | "otf") => Ok(()),
            (Self::Export, "mp4") => Ok(()),
            (Self::Remix, "wav") => Ok(()),
            (Self::Remix, _) => Err(AppError::validation("Tên bản remix phải có đuôi .wav.")),
            (Self::Image, _) => Err(AppError::validation("Choose a PNG, JPEG or WebP image")),
            (Self::Audio, _) => Err(AppError::validation("Chọn tệp MP3, WAV, FLAC hoặc OGG")),
            (Self::Font, _) => Err(AppError::validation("Chọn phông chữ TTF hoặc OTF")),
            (Self::Export, _) => Err(AppError::validation("Tên tệp xuất phải có đuôi .mp4.")),
        }
    }
}

/// Pick an image path without copying the asset or granting WebView filesystem access.
#[tauri::command]
#[specta::specta]
pub async fn choose_scene_image(window: tauri::WebviewWindow) -> Result<Option<String>, AppError> {
    choose_file(window, MediaKind::Image, None).await
}

/// Validate the first video stream off the UI thread before replacing any choice.
#[tauri::command]
#[specta::specta]
pub async fn choose_loop_video(window: tauri::WebviewWindow) -> Result<Option<String>, AppError> {
    let Some(path) = choose_file(window, MediaKind::LoopVideo, None).await? else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        use render_engine::media::{FfmpegSidecar, VideoSource};
        FfmpegSidecar::discover()?.probe(&VideoSource::file(&path)?)?;
        Ok(Some(path))
    })
    .await
    .map_err(|e| AppError::new("video_probe", e.to_string()))?
}

/// A small static poster only. Never stream decoded video through the WebView.
#[tauri::command]
#[specta::specta]
pub async fn loop_video_poster(path: String) -> Result<String, AppError> {
    use base64::Engine;
    use render_engine::media::{FfmpegSidecar, VideoSource};
    MediaKind::LoopVideo.validate(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = FfmpegSidecar::discover()?.poster_jpeg(&VideoSource::file(path)?)?;
        Ok(format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    })
    .await
    .map_err(|e| AppError::new("video_poster", e.to_string()))?
}

/// Pick a local track; cancellation never replaces the current audio.
#[tauri::command]
#[specta::specta]
pub async fn choose_audio_file(window: tauri::WebviewWindow) -> Result<Option<String>, AppError> {
    choose_file(window, MediaKind::Audio, None).await
}

#[tauri::command]
#[specta::specta]
pub async fn choose_font_file(window: tauri::WebviewWindow) -> Result<Option<String>, AppError> {
    choose_file(window, MediaKind::Font, None).await
}

/// Reuse only the filename, not a possibly protected installation directory.
#[tauri::command]
#[specta::specta]
pub async fn choose_export_file(
    window: tauri::WebviewWindow,
    current_path: String,
) -> Result<Option<String>, AppError> {
    choose_file(window, MediaKind::Export, Some(current_path)).await
}

pub(crate) async fn choose_remix(
    window: tauri::WebviewWindow,
    suggested_name: String,
) -> Result<Option<String>, AppError> {
    choose_file(window, MediaKind::Remix, Some(suggested_name)).await
}

#[cfg(any(windows, test))]
fn suggested_filename(current_path: &str, kind: MediaKind) -> &str {
    std::path::Path::new(current_path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.contains(['\0', ':', '"', '<', '>', '|', '?', '*']))
        .filter(|s| kind.validate(s).is_ok())
        .unwrap_or(match kind {
            MediaKind::Remix => "FC Studio Remix.wav",
            _ => "FC Studio.mp4",
        })
}

async fn choose_file(
    window: tauri::WebviewWindow,
    kind: MediaKind,
    current_path: Option<String>,
) -> Result<Option<String>, AppError> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        let suggestion = current_path.map(|path| {
            let dirs = window.path();
            [
                match kind {
                    MediaKind::Remix => dirs.audio_dir(),
                    _ => dirs.video_dir(),
                },
                dirs.download_dir(),
                dirs.document_dir(),
                dirs.home_dir(),
            ]
            .into_iter()
            .flatten()
            .find(|p| p.is_dir())
            .unwrap_or_default()
            .join(suggested_filename(&path, kind))
        });
        let (result, mut receiver) = tauri::async_runtime::channel(1);
        let owner = window.clone();
        window
            .run_on_main_thread(move || {
                let value = owner
                    .hwnd()
                    .map_err(|e| kind.error(e.to_string()))
                    .and_then(|hwnd| open_file_dialog(hwnd.0 as _, kind, suggestion.as_deref()));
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
        let _ = (window, current_path);
        Err(kind.error("Use a file path on this platform"))
    }
}

#[cfg(windows)]
fn open_file_dialog(
    owner: windows_sys::Win32::Foundation::HWND,
    kind: MediaKind,
    suggestion: Option<&std::path::Path>,
) -> Result<Option<String>, AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_NOTESTFILECREATE, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let (filter, title) = match kind {
        MediaKind::LoopVideo => (
            "Video (MP4, MOV, M4V, MKV, WebM, AVI)\0*.mp4;*.mov;*.m4v;*.mkv;*.webm;*.avi\0\0",
            "Chọn video lặp\0",
        ),
        MediaKind::Image => (
            "Ảnh (PNG, JPEG, WebP)\0*.png;*.jpg;*.jpeg;*.webp\0\0",
            "Chọn ảnh nền\0",
        ),
        MediaKind::Audio => (
            "Âm thanh (MP3, WAV, FLAC, OGG)\0*.mp3;*.wav;*.wave;*.flac;*.ogg\0\0",
            "Chọn tệp âm thanh\0",
        ),
        MediaKind::Font => ("Phông chữ (TTF, OTF)\0*.ttf;*.otf\0\0", "Chọn phông chữ\0"),
        MediaKind::Export => ("Video MP4\0*.mp4\0\0", "Chọn nơi lưu video\0"),
        MediaKind::Remix => (
            "Âm thanh WAV 24-bit\0*.wav\0\0",
            "Lưu bản remix mới (không ghi đè)\0",
        ),
    };
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().collect();
    let mut path = vec![0u16; 32768];
    if let Some(suggestion) = suggestion {
        let name: Vec<u16> = suggestion.as_os_str().encode_wide().collect();
        if name.len() < path.len() {
            path[..name.len()].copy_from_slice(&name);
        }
    }
    // The dialog is modal and all referenced buffers outlive the Win32 call.
    let mut request: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    request.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    request.hwndOwner = owner;
    request.lpstrFilter = filter.as_ptr();
    request.nFilterIndex = 1;
    request.lpstrFile = path.as_mut_ptr();
    request.nMaxFile = path.len() as u32;
    request.lpstrTitle = title.as_ptr();
    request.Flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
    let selected = if matches!(kind, MediaKind::Export | MediaKind::Remix) {
        // The exporter probes a unique sibling, never the selected filename.
        request.Flags |= OFN_NOTESTFILECREATE;
        request.lpstrDefExt = match kind {
            MediaKind::Remix => windows_sys::w!("wav"),
            _ => windows_sys::w!("mp4"),
        };
        unsafe { GetSaveFileNameW(&mut request) }
    } else {
        request.Flags |= OFN_FILEMUSTEXIST;
        unsafe { GetOpenFileNameW(&mut request) }
    };
    if selected == 0 {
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
    fn save_dialog_reuses_only_an_mp4_filename() {
        assert_eq!(
            super::suggested_filename("protected/folder/Bài hát.MP4", MediaKind::Export),
            "Bài hát.MP4"
        );
        for input in ["", "folder", "a.mp4.exe", "foo\0bar.mp4"] {
            assert_eq!(super::suggested_filename(input, MediaKind::Export), "FC Studio.mp4");
        }
    }

    #[test]
    fn remix_dialog_reuses_only_a_wav_filename() {
        assert_eq!(
            super::suggested_filename("folder/Nhạc sàn.WAV", MediaKind::Remix),
            "Nhạc sàn.WAV"
        );
        for input in ["", "file.mp4", "track.wav.exe", "a:b?.wav"] {
            assert_eq!(
                super::suggested_filename(input, MediaKind::Remix),
                "FC Studio Remix.wav"
            );
        }
    }

    #[test]
    fn font_dialog_accepts_only_supported_fonts() {
        for name in ["Hà Nội.TTF", "Demo.otf"] {
            assert!(MediaKind::Font.validate(name).is_ok());
            assert!(MediaKind::Audio.validate(name).is_err());
            assert!(MediaKind::Image.validate(name).is_err());
        }
        for name in ["", "cover.jpg", "font.ttf.exe", "track.mp3", "font.woff"] {
            assert!(MediaKind::Font.validate(name).is_err());
        }
    }

    #[test]
    fn loop_video_picker_filters_extensions() {
        for p in ["mưa.MP4", "a.mov", "b.m4v", "c.mkv", "d.webm", "e.avi"] {
            MediaKind::LoopVideo.validate(p).unwrap();
        }
        for p in ["", "a.jpg", "song.mp3", "clip.mp4.exe"] {
            assert!(MediaKind::LoopVideo.validate(p).is_err());
        }
    }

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
