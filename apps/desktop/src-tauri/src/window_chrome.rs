use std::mem::size_of;
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    },
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST},
    },
};

const fn colorref(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// Tint just the native non-client area. DWM keeps the real caption buttons,
/// resizing and Snap. Older Windows builds use Tauri's dark window theme.
pub fn apply(hwnd: HWND) {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    let read_contrast = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            std::ptr::from_mut(&mut contrast).cast(),
            0,
        )
    };
    if read_contrast == 0 || contrast.dwFlags & HCF_HIGHCONTRASTON != 0 {
        return;
    }

    // Match --surface-panel and the foreground in editor-theme.css.
    for (attribute, color) in [
        (DWMWA_CAPTION_COLOR, colorref(0x11, 0x14, 0x1a)),
        (DWMWA_BORDER_COLOR, colorref(0x22, 0x26, 0x30)),
        (DWMWA_TEXT_COLOR, colorref(0xe8, 0xed, 0xf4)),
    ] {
        // Windows 10 doesn't implement these color attributes. Failure is
        // harmless and must not block startup or change the preview surface.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                std::ptr::from_ref(&color).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}
