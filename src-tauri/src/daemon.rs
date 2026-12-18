//! Pure Win32 daemon process: zero Tauri, zero WebView2, ~10-15 MB RAM idle.
//! Spawns `--ui` child process on demand only when the user opens Settings.

#[cfg(windows)]
pub mod imp {
    use crate::audio::AudioController;
    use crate::config::AppConfig;
    use crate::flyout_native::{FlyoutContent, NativeFlyout};
    use crate::ipc::{
        generate_session_token, spawn_ipc_server, IpcCommand, RuntimeInfo, UiNavRequest,
    };
    use crate::keyboard::{self, KeyboardEvent, LockKeyEvent, LockKeyKind};
    use crate::theme;
    use crate::win_tray::{
        NativeTray, CMD_CHECK_UPDATE, CMD_OPEN_ABOUT, CMD_OPEN_SETTINGS, CMD_PREVIEW_LOCK,
        CMD_PREVIEW_VOLUME, CMD_QUIT, CMD_TOGGLE_AUTOSTART, WM_TRAY_CALLBACK,
    };
    use parking_lot::{Mutex, RwLock};
    use std::collections::VecDeque;
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use windows::core::w;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
        WPARAM,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
    };
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW,
        GetWindowLongPtrW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
        SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TranslateMessage, GWLP_USERDATA, MSG,
        SW_RESTORE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
        WM_RBUTTONUP, WNDCLASSW,
    };

    const WM_SHOW_FLYOUT: u32 = WM_APP + 20;

    fn now_millis() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    struct SingleInstanceGuard(HANDLE);
    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn acquire_single_instance() -> Option<SingleInstanceGuard> {
        unsafe {
            let h = CreateMutexW(None, true, w!("Local\\MoeFlyout_SingleInstance_Mutex")).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                return None;
            }
            Some(SingleInstanceGuard(h))
        }
    }

    struct SharedCore {
        config: RwLock<AppConfig>,
        audio: AudioController,
        pending: Mutex<VecDeque<FlyoutContent>>,
        daemon_hwnd: AtomicU64,
        last_volume_emit_ms: AtomicU64,
        startup_ready: AtomicBool,
        ui_child: Mutex<Option<Child>>,
        pending_ui_nav: Mutex<Option<UiNavRequest>>,
        ipc_port: u16,
        ipc_token: String,
    }

    impl SharedCore {
        fn enqueue_flyout(&self, content: FlyoutContent) {
            if matches!(content, FlyoutContent::Volume(_)) {
                self.last_volume_emit_ms
                    .store(now_millis(), Ordering::SeqCst);
            }
            {
                let mut q = self.pending.lock();
                q.clear();
                q.push_back(content);
            }
            let raw = self.daemon_hwnd.load(Ordering::SeqCst);
            if raw != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(raw as *mut _),
                        WM_SHOW_FLYOUT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }

        fn open_settings_ui(&self, tab: &str, check_update: bool) {
            let mut guard = self.ui_child.lock();
            if let Some(ref mut child) = *guard {
                if let Ok(None) = child.try_wait() {
                    *self.pending_ui_nav.lock() = Some(UiNavRequest {
                        tab: tab.to_string(),
                        check_update,
                    });
                    unsafe {
                        if let Ok(hwnd) = FindWindowW(None, w!("MoeFlyout 设置")) {
                            if !hwnd.is_invalid() {
                                let _ = ShowWindow(hwnd, SW_RESTORE);
                                let _ = SetForegroundWindow(hwnd);
                            }
                        }
                    }
                    return;
                }
            }
            *guard = None;
            *self.pending_ui_nav.lock() = None;

            if let Ok(exe) = std::env::current_exe() {
                let mut cmd = Command::new(exe);
                cmd.args([
                    "--ui",
                    "--ipc-port",
                    &self.ipc_port.to_string(),
                    "--ipc-token",
                    &self.ipc_token,
                    "--tab",
                    tab,
                ]);
                if check_update {
                    cmd.arg("--check-update");
                }
                if let Ok(child) = cmd.spawn() {
                    *guard = Some(child);
                }
            }
        }
    }

    struct DaemonWndData {
        core: Arc<SharedCore>,
        flyout: NativeFlyout,
        tray: NativeTray,
        wm_taskbar_created: u32,
    }

    pub fn run_daemon() {
        let Some(_guard) = acquire_single_instance() else {
            return;
        };

        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let mut initial_config = AppConfig::load();
        initial_config.auto_start = theme::get_auto_start();
        keyboard::set_intercept_volume_keys(
            initial_config.volume_enabled && initial_config.intercept_volume_keys,
        );

        let token = generate_session_token();

        // Build placeholder shared core after audio controller is created
        let core_holder: Arc<Mutex<Option<Arc<SharedCore>>>> = Arc::new(Mutex::new(None));
        let holder_audio = Arc::clone(&core_holder);

        let audio = AudioController::start(move |vol_state| {
            let core_opt = holder_audio.lock().clone();
            let Some(core) = core_opt else { return };
            if !core.startup_ready.load(Ordering::SeqCst) {
                return;
            }
            if !core.config.read().volume_enabled {
                return;
            }
            core.enqueue_flyout(FlyoutContent::Volume(vol_state));
        });

        let holder_ipc = Arc::clone(&core_holder);
        let ipc_port = spawn_ipc_server(token.clone(), move |cmd| {
            let core = holder_ipc
                .lock()
                .clone()
                .ok_or_else(|| "Daemon not ready".to_string())?;
            handle_ipc_command(&core, cmd)
        })
        .unwrap_or(0);

        let core = Arc::new(SharedCore {
            config: RwLock::new(initial_config.clone()),
            audio: audio.clone(),
            pending: Mutex::new(VecDeque::new()),
            daemon_hwnd: AtomicU64::new(0),
            last_volume_emit_ms: AtomicU64::new(0),
            startup_ready: AtomicBool::new(false),
            ui_child: Mutex::new(None),
            pending_ui_nav: Mutex::new(None),
            ipc_port,
            ipc_token: token,
        });
        *core_holder.lock() = Some(Arc::clone(&core));

        // Start keyboard listener (Lock Keys + Intercepted Volume Keys)
        let core_kb = Arc::clone(&core);
        keyboard::start_keyboard_listener(move |ev| {
            if !core_kb.startup_ready.load(Ordering::SeqCst) {
                return;
            }
            let cfg = core_kb.config.read().clone();
            match ev {
                KeyboardEvent::VolumeStepUp
                | KeyboardEvent::VolumeStepDown
                | KeyboardEvent::VolumeMuteToggle => {
                    if !cfg.volume_enabled {
                        return;
                    }
                    let step = cfg.volume_scroll_step.max(1) as i32;
                    let pressed_at = now_millis();
                    match ev {
                        KeyboardEvent::VolumeStepUp => core_kb.audio.step_volume(step),
                        KeyboardEvent::VolumeStepDown => core_kb.audio.step_volume(-step),
                        KeyboardEvent::VolumeMuteToggle => core_kb.audio.toggle_mute(),
                        _ => {}
                    }
                    let core_fb = Arc::clone(&core_kb);
                    thread::spawn(move || {
                        thread::sleep(Duration::from_millis(45));
                        let last = core_fb.last_volume_emit_ms.load(Ordering::SeqCst);
                        if last + 15 < pressed_at {
                            let vol = core_fb.audio.get_state();
                            core_fb.enqueue_flyout(FlyoutContent::Volume(vol));
                        }
                    });
                }
                KeyboardEvent::VolumeKeyPassive => {
                    if !cfg.volume_enabled {
                        return;
                    }
                    let core_fb = Arc::clone(&core_kb);
                    let pressed_at = now_millis();
                    thread::spawn(move || {
                        thread::sleep(Duration::from_millis(45));
                        let last = core_fb.last_volume_emit_ms.load(Ordering::SeqCst);
                        if last + 20 < pressed_at {
                            let vol = core_fb.audio.get_state();
                            core_fb.enqueue_flyout(FlyoutContent::Volume(vol));
                        }
                    });
                }
                KeyboardEvent::LockKey(lock_ev) => {
                    if !cfg.lock_keys_enabled {
                        return;
                    }
                    let allowed = match lock_ev.key {
                        LockKeyKind::CapsLock => cfg.lock_caps,
                        LockKeyKind::NumLock => cfg.lock_num,
                        LockKeyKind::ScrollLock => cfg.lock_scroll,
                        LockKeyKind::Insert => cfg.lock_insert,
                    };
                    if !allowed || (cfg.lock_only_when_on && !lock_ev.is_on) {
                        return;
                    }
                    core_kb.enqueue_flyout(FlyoutContent::LockKey(lock_ev));
                }
            }
        });

        unsafe {
            let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
            let class_name = w!("MoeFlyoutDaemonTrayClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(daemon_wnd_proc),
                hInstance: hinstance,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let Ok(daemon_hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                w!("MoeFlyoutDaemon"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                hinstance,
                None,
            ) else {
                return;
            };

            core.daemon_hwnd
                .store(daemon_hwnd.0 as u64, Ordering::SeqCst);

            let sys_theme = theme::get_system_theme();
            let core_resize = Arc::clone(&core);
            let on_resize = Box::new(move |is_vol: bool, new_w: u16, new_h: u16| {
                let mut cfg = core_resize.config.write();
                if is_vol {
                    cfg.volume_width = new_w;
                    cfg.volume_height = new_h;
                } else {
                    cfg.lock_width = new_w;
                    cfg.lock_height = new_h;
                }
                cfg.sanitize();
                let _ = cfg.save();
            });
            let Ok(flyout) = NativeFlyout::new(audio, initial_config, sys_theme, on_resize) else {
                return;
            };
            let tray = NativeTray::new(daemon_hwnd);
            let wm_taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));

            let mut wnd_data = Box::new(DaemonWndData {
                core: Arc::clone(&core),
                flyout,
                tray,
                wm_taskbar_created,
            });
            SetWindowLongPtrW(
                daemon_hwnd,
                GWLP_USERDATA,
                wnd_data.as_mut() as *mut DaemonWndData as isize,
            );

            // Settle period + trim working set for minimal idle memory footprint
            let core_ready = Arc::clone(&core);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(400));
                core_ready.startup_ready.store(true, Ordering::SeqCst);
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            });

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // Clean up any running --ui child on exit
            if let Some(mut child) = core.ui_child.lock().take() {
                let _ = child.kill();
            }
            SetWindowLongPtrW(daemon_hwnd, GWLP_USERDATA, 0);
        }
    }

    fn handle_ipc_command(
        core: &Arc<SharedCore>,
        cmd: IpcCommand,
    ) -> Result<serde_json::Value, String> {
        match cmd {
            IpcCommand::GetConfig => {
                let mut cfg = core.config.read().clone();
                cfg.auto_start = theme::get_auto_start();
                serde_json::to_value(cfg).map_err(|e| e.to_string())
            }
            IpcCommand::SaveConfig(mut next) => {
                next.sanitize();
                let prev_auto = core.config.read().auto_start;
                if next.auto_start != prev_auto {
                    theme::set_auto_start(next.auto_start)?;
                }
                next.save()?;
                keyboard::set_intercept_volume_keys(
                    next.volume_enabled && next.intercept_volume_keys,
                );
                *core.config.write() = next.clone();
                serde_json::to_value(next).map_err(|e| e.to_string())
            }
            IpcCommand::GetRuntimeInfo => {
                let info = RuntimeInfo {
                    version: env!("CARGO_PKG_VERSION").to_string(),
                    config_path: AppConfig::config_path().to_string_lossy().to_string(),
                    is_portable: AppConfig::is_portable(),
                };
                serde_json::to_value(info).map_err(|e| e.to_string())
            }
            IpcCommand::PreviewVolume => {
                let vol = core.audio.get_state();
                core.enqueue_flyout(FlyoutContent::Volume(vol));
                Ok(serde_json::Value::Null)
            }
            IpcCommand::PreviewLock { key, is_on } => {
                let kind = match key.as_str() {
                    "numLock" => LockKeyKind::NumLock,
                    "scrollLock" => LockKeyKind::ScrollLock,
                    "insert" => LockKeyKind::Insert,
                    _ => LockKeyKind::CapsLock,
                };
                core.enqueue_flyout(FlyoutContent::LockKey(LockKeyEvent { key: kind, is_on }));
                Ok(serde_json::Value::Null)
            }
            IpcCommand::ConsumeUiNav => {
                let nav = core.pending_ui_nav.lock().take();
                serde_json::to_value(nav).map_err(|e| e.to_string())
            }
        }
    }

    unsafe extern "system" fn daemon_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DaemonWndData;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let data = &mut *ptr;

        if msg == data.wm_taskbar_created && data.wm_taskbar_created != 0 {
            data.tray.re_add();
            return LRESULT(0);
        }

        match msg {
            WM_SHOW_FLYOUT => {
                let content_opt = data.core.pending.lock().pop_front();
                if let Some(content) = content_opt {
                    let cfg = data.core.config.read().clone();
                    let sys = theme::get_system_theme();
                    data.flyout.show(content, cfg, sys);
                }
                LRESULT(0)
            }
            WM_TRAY_CALLBACK => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP {
                    let vol = data.core.audio.get_state();
                    data.core.enqueue_flyout(FlyoutContent::Volume(vol));
                } else if ev == WM_LBUTTONDBLCLK {
                    data.core.open_settings_ui("general", false);
                } else if ev == WM_RBUTTONUP {
                    let mut cfg = data.core.config.read().clone();
                    cfg.auto_start = theme::get_auto_start();
                    if let Some(cmd) = data.tray.show_context_menu(&cfg) {
                        match cmd {
                            CMD_OPEN_SETTINGS => data.core.open_settings_ui("general", false),
                            CMD_CHECK_UPDATE => data.core.open_settings_ui("about", true),
                            CMD_OPEN_ABOUT => data.core.open_settings_ui("about", false),
                            CMD_PREVIEW_VOLUME => {
                                let vol = data.core.audio.get_state();
                                data.core.enqueue_flyout(FlyoutContent::Volume(vol));
                            }
                            CMD_PREVIEW_LOCK => {
                                data.core.enqueue_flyout(FlyoutContent::LockKey(LockKeyEvent {
                                    key: LockKeyKind::CapsLock,
                                    is_on: true,
                                }));
                            }
                            CMD_TOGGLE_AUTOSTART => {
                                let next = !cfg.auto_start;
                                if theme::set_auto_start(next).is_ok() {
                                    let mut guard = data.core.config.write();
                                    guard.auto_start = next;
                                    let _ = guard.save();
                                }
                            }
                            CMD_QUIT => {
                                data.tray.remove();
                                PostQuitMessage(0);
                            }
                            _ => {}
                        }
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(windows)]
pub use imp::run_daemon;

#[cfg(not(windows))]
pub fn run_daemon() {}
