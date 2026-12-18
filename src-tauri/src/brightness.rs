//! Lightweight native screen brightness monitor & controller via Win32 `\\.\LCD` IOCTL.
//! Zero WMI/COM bloat: on desktop PCs without an internal laptop panel, the monitor exits immediately
//! with 0% CPU and 0 KB overhead.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrightnessState {
    pub level: u32,
    pub available: bool,
}

impl Default for BrightnessState {
    fn default() -> Self {
        Self {
            level: 50,
            available: false,
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::BrightnessState;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    // Standard Windows Video IOCTL codes (ntddvdeo.h)
    const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
    const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct DisplayBrightness {
        display_policy: u8, // 1 = AC, 2 = DC, 3 = Both
        ac_brightness: u8,
        dc_brightness: u8,
    }

    fn open_lcd_handle(write: bool) -> Option<HANDLE> {
        unsafe {
            let access = if write {
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0
            } else {
                FILE_GENERIC_READ.0
            };
            CreateFileW(
                w!("\\\\.\\LCD"),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
            .ok()
        }
    }

    fn query_brightness_handle(h: HANDLE) -> Option<u32> {
        unsafe {
            let mut db = DisplayBrightness::default();
            let mut returned: u32 = 0;
            DeviceIoControl(
                h,
                IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
                None,
                0,
                Some(&mut db as *mut _ as *mut c_void),
                std::mem::size_of::<DisplayBrightness>() as u32,
                Some(&mut returned),
                None,
            )
            .ok()?;
            // Use active policy (1 = AC, 2 = DC)
            let val = if db.display_policy == 2 {
                db.dc_brightness
            } else {
                db.ac_brightness
            };
            Some((val as u32).min(100))
        }
    }

    #[derive(Clone)]
    pub struct BrightnessController {
        enabled: Arc<AtomicBool>,
    }

    impl BrightnessController {
        pub fn start<F>(initial_enabled: bool, on_change: F) -> Self
        where
            F: Fn(BrightnessState) + Send + Sync + 'static,
        {
            let enabled = Arc::new(AtomicBool::new(initial_enabled));
            let enabled_clone = Arc::clone(&enabled);

            thread::Builder::new()
                .name("moeflyout-brightness".to_string())
                .spawn(move || {
                    // Check once whether an internal LCD backlight device exists; if not, exit cleanly.
                    let Some(h) = open_lcd_handle(false) else {
                        return;
                    };
                    let mut last = query_brightness_handle(h);
                    loop {
                        thread::sleep(Duration::from_millis(160));
                        if !enabled_clone.load(Ordering::Relaxed) {
                            last = query_brightness_handle(h);
                            continue;
                        }
                        if let Some(cur) = query_brightness_handle(h) {
                            if Some(cur) != last {
                                last = Some(cur);
                                on_change(BrightnessState {
                                    level: cur,
                                    available: true,
                                });
                            }
                        }
                    }
                })
                .expect("failed to spawn brightness thread");

            Self { enabled }
        }

        pub fn set_enabled(&self, enabled: bool) {
            self.enabled.store(enabled, Ordering::Relaxed);
        }

        pub fn get_state(&self) -> BrightnessState {
            if let Some(h) = open_lcd_handle(false) {
                let level = query_brightness_handle(h);
                unsafe {
                    let _ = CloseHandle(h);
                }
                if let Some(lv) = level {
                    return BrightnessState {
                        level: lv,
                        available: true,
                    };
                }
            }
            BrightnessState::default()
        }

        pub fn set_level(&self, level: u32) -> bool {
            let clamped = level.min(100) as u8;
            let Some(h) = open_lcd_handle(true) else {
                return false;
            };
            let db = DisplayBrightness {
                display_policy: 3, // Apply to both AC and DC
                ac_brightness: clamped,
                dc_brightness: clamped,
            };
            let mut returned: u32 = 0;
            let ok = unsafe {
                let r = DeviceIoControl(
                    h,
                    IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
                    Some(&db as *const _ as *const c_void),
                    std::mem::size_of::<DisplayBrightness>() as u32,
                    None,
                    0,
                    Some(&mut returned),
                    None,
                )
                .is_ok();
                let _ = CloseHandle(h);
                r
            };
            ok
        }

        pub fn step_level(&self, delta: i32) {
            let cur = self.get_state();
            if cur.available {
                let next = (cur.level as i32 + delta).clamp(0, 100) as u32;
                self.set_level(next);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::BrightnessState;

    #[derive(Clone)]
    pub struct BrightnessController;

    impl BrightnessController {
        pub fn start<F>(_initial_enabled: bool, _on_change: F) -> Self
        where
            F: Fn(BrightnessState) + Send + Sync + 'static,
        {
            Self
        }
        pub fn set_enabled(&self, _enabled: bool) {}
        pub fn get_state(&self) -> BrightnessState {
            BrightnessState::default()
        }
        pub fn set_level(&self, _level: u32) -> bool {
            false
        }
        pub fn step_level(&self, _delta: i32) {}
    }
}

pub use imp::BrightnessController;
