use project_schema::AppError;

/// Pick an image path without copying the asset or granting WebView filesystem access.
#[tauri::command]
#[specta::specta]
pub async fn choose_scene_image(window: tauri::WebviewWindow) -> Result<Option<String>, AppError> {
    #[cfg(windows)]
    {
        let (result, mut receiver) = tauri::async_runtime::channel(1);
        let owner = window.clone();
        window
            .run_on_main_thread(move || {
                let value = owner
                    .hwnd()
                    .map_err(|e| AppError::new("image_dialog", e.to_string()))
                    .and_then(|hwnd| open_image_dialog(hwnd.0 as _));
                let _ = result.try_send(value);
            })
            .map_err(|e| AppError::new("image_dialog", e.to_string()))?;
        receiver
            .recv()
            .await
            .ok_or_else(|| AppError::new("image_dialog", "The file picker closed unexpectedly"))?
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Err(AppError::new("image_dialog", "Use an image path on this platform"))
    }
}

#[cfg(windows)]
fn open_image_dialog(
    owner: windows_sys::Win32::Foundation::HWND,
) -> Result<Option<String>, AppError> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OPENFILENAMEW, OFN_EXPLORER, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    };

    let filter: Vec<u16> = "Ảnh (PNG, JPEG, WebP)\0*.png;*.jpg;*.jpeg;*.webp\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Chọn ảnh nền\0".encode_utf16().collect();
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
    request.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
    if unsafe { GetOpenFileNameW(&mut request) } == 0 {
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            return Ok(None);
        }
        return Err(AppError::new("image_dialog", format!("Windows file picker: {code:#x}")));
    }

    let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    let chosen = String::from_utf16(&path[..end])
        .map_err(|_| AppError::validation("Invalid Unicode in image path"))?;
    let extension = std::path::Path::new(&chosen)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        return Err(AppError::validation("Choose a PNG, JPEG or WebP image"));
    }
    Ok(Some(chosen))
}

