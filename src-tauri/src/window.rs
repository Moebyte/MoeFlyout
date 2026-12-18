use crate::config::AppConfig;

#[cfg(windows)]
mod imp {
    use super::AppConfig;
    use std::ffi::c_void;
    use tauri::WebviewWindow;
    use windows::core::s;
    use windows::Win32::Foundation::{BOOL, HWND, POINT, RECT};
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE,
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowLongW, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE,
        GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WS_BORDER, WS_CAPTION, WS_EX_APPWINDOW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME,
    };

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut c_void,
        cb_data: usize,
    }

    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    /// Apply real-time frosted Acrylic glass via SetWindowCompositionAttribute.
    /// Unlike DWMWA_SYSTEMBACKDROP_TYPE (which falls back to opaque solid color on inactive
    /// WS_EX_NOACTIVATE flyout windows), ACCENT_ENABLE_ACRYLICBLURBEHIND keeps genuine frosted
    /// blur active at all times without stealing focus.
    unsafe fn apply_true_acrylic(hwnd: HWND, is_dark: bool) {
        type SwcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

        let Ok(user32) = GetModuleHandleA(s!("user32.dll")) else {
            return;
        };
        let Some(proc_addr) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return;
        };
        let swca: SwcaFn = std::mem::transmute(proc_addr);

        // Carefully tuned translucent frosted glass tint (R, G, B, A):
        // Light: airy translucent frosted glass (~50% alpha) so colors/text behind softly blur through
        // Dark: sleek smoky glass (~62% alpha) with crisp legibility
        let (r, g, b, a): (u32, u32, u32, u32) = if is_dark {
            (24, 24, 30, 158)
        } else {
            (240, 243, 248, 128)
        };
        let gradient_color = r | (g << 8) | (b << 16) | (a << 24);

        let mut policy = AccentPolicy {
            accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            accent_flags: 0,
            gradient_color,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: &mut policy as *mut _ as *mut c_void,
            cb_data: std::mem::size_of_val(&policy),
        };
        let _ = swca(hwnd, &mut data);
    }

    fn get_hwnd(window: &WebviewWindow) -> Option<HWND> {
        window.hwnd().ok().map(|h| HWND(h.0))
    }

    pub fn apply_dark_mode_titlebar(window: &WebviewWindow, is_dark: bool) {
        let Some(hwnd) = get_hwnd(window) else {
            return;
        };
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

    /// Configure the flyout window with genuine always-active frosted Acrylic blur,
    /// single razor-sharp Win11 native rounded border + soft shadow, and no-activate styles.
    pub fn configure_flyout_window(window: &WebviewWindow, is_dark: bool) {
        let Some(hwnd) = get_hwnd(window) else {
            return;
        };
        unsafe {
            // Strip any WS_CAPTION / WS_THICKFRAME / WS_BORDER so Windows NEVER draws a top titlebar strip
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let clean_style = (style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_BORDER.0)) | WS_POPUP.0;
            SetWindowLongW(hwnd, GWL_STYLE, clean_style as i32);

            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let new_style = (ex_style & !WS_EX_APPWINDOW.0)
                | WS_EX_NOACTIVATE.0
                | WS_EX_TOOLWINDOW.0
                | WS_EX_TOPMOST.0;
            SetWindowLongW(hwnd, GWL_EXSTYLE, new_style as i32);

            // Extend glass frame into entire client area
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

            // Disable DWMSBT so it does not conflict with SWCA always-active Acrylic
            let backdrop_none = DWMSBT_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop_none as *const _ as *const _,
                std::mem::size_of_val(&backdrop_none) as u32,
            );

            // Native Windows 11 single crisp rounded edge + elevation shadow
            let corner_pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_pref as *const _ as *const _,
                std::mem::size_of_val(&corner_pref) as u32,
            );

            let dark_val = BOOL::from(is_dark);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                std::mem::size_of_val(&dark_val) as u32,
            );

            apply_true_acrylic(hwnd, is_dark);

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn target_work_area(follow_cursor: bool) -> RECT {
        unsafe {
            let pt = if follow_cursor {
                let mut cursor = POINT::default();
                if GetCursorPos(&mut cursor).is_ok() {
                    cursor
                } else {
                    POINT { x: 0, y: 0 }
                }
            } else {
                POINT { x: 0, y: 0 }
            };

            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info).as_bool() {
                return info.rcWork;
            }
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        }
    }

    pub fn position_and_show_flyout(
        window: &WebviewWindow,
        config: &AppConfig,
        is_dark: bool,
        logical_width: f64,
        logical_height: f64,
    ) {
        let Some(hwnd) = get_hwnd(window) else {
            return;
        };
        unsafe {
            // Keep Acrylic tint and native border synced with light/dark theme
            let dark_val = BOOL::from(is_dark);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                std::mem::size_of_val(&dark_val) as u32,
            );
            apply_true_acrylic(hwnd, is_dark);

            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi > 0 { dpi as f64 / 96.0 } else { 1.0 };

            let w = (logical_width * scale).round() as i32;
            let h = (logical_height * scale).round() as i32;
            let ox = (config.offset_x as f64 * scale).round() as i32;
            let oy = (config.offset_y as f64 * scale).round() as i32;
            let edge_margin = (16.0 * scale).round() as i32;

            let work = target_work_area(config.follow_cursor_monitor);
            let work_w = work.right - work.left;
            let is_top = config.flyout_position.starts_with("top-");

            let x = match config.flyout_position.as_str() {
                "top-left" | "bottom-left" => work.left + edge_margin + ox,
                "top-right" | "bottom-right" => work.right - w - edge_margin - ox,
                _ => work.left + (work_w - w) / 2 + ox,
            };

            let target_y = if is_top {
                work.top + edge_margin + oy
            } else {
                work.bottom - h - oy
            };

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                target_y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }

    pub fn hide_flyout_window(window: &WebviewWindow) {
        if let Some(hwnd) = get_hwnd(window) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::AppConfig;
    use tauri::WebviewWindow;

    pub fn apply_dark_mode_titlebar(_window: &WebviewWindow, _is_dark: bool) {}
    pub fn configure_flyout_window(_window: &WebviewWindow, _is_dark: bool) {}
    pub fn position_and_show_flyout(
        window: &WebviewWindow,
        _config: &AppConfig,
        _is_dark: bool,
        _logical_width: f64,
        _logical_height: f64,
    ) {
        let _ = window.show();
    }
    pub fn hide_flyout_window(window: &WebviewWindow) {
        let _ = window.hide();
    }
}

pub use imp::{
    apply_dark_mode_titlebar, configure_flyout_window, hide_flyout_window, position_and_show_flyout,
};
