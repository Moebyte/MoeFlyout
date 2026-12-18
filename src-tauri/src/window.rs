#[cfg(windows)]
pub fn apply_dark_mode_titlebar(window: &tauri::WebviewWindow, is_dark: bool) {
    use windows::Win32::Foundation::{BOOL, HWND};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};

    let Ok(raw) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(raw.0);
    unsafe {
        let dark_val = BOOL::from(is_dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const _,
            std::mem::size_of_val(&dark_val) as u32,
        );
    }
}

#[cfg(not(windows))]
pub fn apply_dark_mode_titlebar(_window: &tauri::WebviewWindow, _is_dark: bool) {}
