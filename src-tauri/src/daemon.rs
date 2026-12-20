//! Pure Win32 daemon process: zero Tauri, zero WebView2, ~3 MB RAM idle.
//! Spawns `--ui` child process on demand only when the user opens Settings.

#[cfg(windows)]
pub mod imp {
    use crate::audio::AudioController;
    use crate::brightness::{BrightnessController, BrightnessState};
    use crate::config::AppConfig;
    use crate::flyout_native::{FlyoutContent, NativeFlyout};
    use crate::ipc::{
        generate_session_token, spawn_ipc_server, IpcCommand, RuntimeInfo, UiNavRequest,
    };
    use crate::keyboard::{self, KeyboardEvent, LockKeyEvent, LockKeyKind};
    use crate::media::{self, MediaState};
    use crate::theme;
    use crate::win_tray::{
        NativeTray, CMD_CHECK_UPDATE, CMD_DEVICE_BASE, CMD_OPEN_ABOUT, CMD_OPEN_SETTINGS,
        CMD_PREVIEW_LOCK, CMD_PREVIEW_VOLUME, CMD_QUIT, CMD_TOGGLE_AUTOSTART, CMD_TOGGLE_MIC,
        WM_TRAY_CALLBACK,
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
    use windows::Win32::UI::Input::Ime::ImmDisableIME;
    use windows::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DispatchMessageW,
        FindWindowW, GetMessageW, GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage,
        RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
        ShowWindow, TranslateMessage, GWLP_USERDATA, MSG, MSGFLT_ALLOW, SW_RESTORE,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_DWMCOLORIZATIONCOLORCHANGED, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW,
    };

    const WM_SHOW_FLYOUT: u32 = WM_APP + 20;
    const WM_SHUTDOWN_DAEMON: u32 = WM_APP + 21;
    const TIMER_TRAY_RETRY: usize = 1;
    const TRAY_RETRY_FAST_MS: u32 = 1000;
    const TRAY_RETRY_SLOW_MS: u32 = 5000;

    fn now_millis() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn is_fullscreen_active() -> bool {
        unsafe {
            SHQueryUserNotificationState()
                .map(|s| {
                    s == QUNS_BUSY
                        || s == QUNS_RUNNING_D3D_FULL_SCREEN
                        || s == QUNS_PRESENTATION_MODE
                })
                .unwrap_or(false)
        }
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

    struct PendingShow {
        content: FlyoutContent,
        bypass_fullscreen: bool,
    }

    struct SharedCore {
        config: RwLock<AppConfig>,
        audio: AudioController,
        brightness: BrightnessController,
        pending: Mutex<VecDeque<PendingShow>>,
        daemon_hwnd: AtomicU64,
        last_volume_emit_ms: AtomicU64,
        startup_ready: AtomicBool,
        shutting_down_for_update: AtomicBool,
        ui_child: Mutex<Option<Child>>,
        pending_ui_nav: Mutex<Option<UiNavRequest>>,
        ipc_port: u16,
        ipc_token: String,
    }

    impl SharedCore {
        fn enqueue_flyout(&self, content: FlyoutContent, bypass_fullscreen: bool) {
            if matches!(content, FlyoutContent::Volume(_)) {
                self.last_volume_emit_ms
                    .store(now_millis(), Ordering::SeqCst);
            }
            {
                let mut q = self.pending.lock();
                q.clear();
                q.push_back(PendingShow {
                    content,
                    bypass_fullscreen,
                });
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
            self.open_settings_ui_ext(tab, check_update, false);
        }

        fn open_settings_ui_ext(&self, tab: &str, check_update: bool, just_updated: bool) {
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
                if just_updated {
                    cmd.arg("--updated");
                }
                if let Ok(child) = cmd.spawn() {
                    *guard = Some(child);
                }
            }
        }

        fn request_shutdown(&self) {
            let raw = self.daemon_hwnd.load(Ordering::SeqCst);
            if raw != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(raw as *mut _),
                        WM_SHUTDOWN_DAEMON,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    }

    struct DaemonWndData {
        core: Arc<SharedCore>,
        flyout: NativeFlyout,
        tray: NativeTray,
        wm_taskbar_created: u32,
        tray_retry_ticks: u32,
    }

    fn sync_keyboard_settings(cfg: &AppConfig) {
        keyboard::set_intercept_volume_keys(cfg.volume_enabled && cfg.intercept_volume_keys);
        keyboard::set_media_keys_enabled(cfg.media_enabled);
        keyboard::set_mic_hotkey(cfg.mic_mute_enabled, &cfg.mic_mute_hotkey);
    }

    pub fn run_daemon(post_update: bool) {
        let Some(_guard) = acquire_single_instance() else {
            return;
        };

        // Best-effort cleanup of any leftover `.exe.old` from a previous NTFS hot-swap update
        if let Ok(exe) = std::env::current_exe() {
            let old_path = exe.with_extension("exe.old");
            let _ = std::fs::remove_file(old_path);
        }

        unsafe {
            // 守护进程与弹窗均无需文本输入，提前禁用 IME 以避免搜狗等输入法 DLL 注入常驻内存与线程
            let _ = ImmDisableIME(u32::MAX);
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let mut initial_config = AppConfig::load();
        initial_config.auto_start = theme::get_auto_start();
        initial_config.elevated_auto_start = theme::get_elevated_auto_start();
        sync_keyboard_settings(&initial_config);

        let token = generate_session_token();
        let core_holder: Arc<Mutex<Option<Arc<SharedCore>>>> = Arc::new(Mutex::new(None));

        let holder_audio = Arc::clone(&core_holder);
        let audio = AudioController::start(move |vol_state| {
            let Some(core) = holder_audio.lock().clone() else {
                return;
            };
            if !core.startup_ready.load(Ordering::SeqCst) {
                return;
            }
            if !core.config.read().volume_enabled {
                return;
            }
            core.enqueue_flyout(FlyoutContent::Volume(vol_state), false);
        });

        let holder_br = Arc::clone(&core_holder);
        let brightness = BrightnessController::start(initial_config.brightness_enabled, move |br| {
            let Some(core) = holder_br.lock().clone() else {
                return;
            };
            if !core.startup_ready.load(Ordering::SeqCst) {
                return;
            }
            if !core.config.read().brightness_enabled {
                return;
            }
            core.enqueue_flyout(FlyoutContent::Brightness(br), false);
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
            brightness: brightness.clone(),
            pending: Mutex::new(VecDeque::new()),
            daemon_hwnd: AtomicU64::new(0),
            last_volume_emit_ms: AtomicU64::new(0),
            startup_ready: AtomicBool::new(false),
            shutting_down_for_update: AtomicBool::new(false),
            ui_child: Mutex::new(None),
            pending_ui_nav: Mutex::new(None),
            ipc_port,
            ipc_token: token,
        });
        *core_holder.lock() = Some(Arc::clone(&core));

        // Start global keyboard hook listener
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
                            core_fb.enqueue_flyout(FlyoutContent::Volume(vol), false);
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
                            core_fb.enqueue_flyout(FlyoutContent::Volume(vol), false);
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
                    core_kb.enqueue_flyout(FlyoutContent::LockKey(lock_ev), false);
                }
                KeyboardEvent::MicMuteToggle => {
                    if !cfg.mic_mute_enabled {
                        return;
                    }
                    let mic = core_kb.audio.toggle_mic_mute();
                    core_kb.enqueue_flyout(FlyoutContent::Microphone(mic), false);
                }
                KeyboardEvent::MediaKey => {
                    if !cfg.media_enabled {
                        return;
                    }
                    let core_m = Arc::clone(&core_kb);
                    thread::spawn(move || {
                        // Brief delay so player updates play/pause or track title first
                        thread::sleep(Duration::from_millis(90));
                        if let Some(m) = media::query_current_media() {
                            core_m.enqueue_flyout(FlyoutContent::Media(m), false);
                        }
                    });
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
            let Ok(flyout) = NativeFlyout::new(
                audio,
                brightness,
                initial_config,
                sys_theme,
                on_resize,
            ) else {
                return;
            };
            let wm_taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));

            // Allow Shell broadcasts and tray callbacks across UIPI when running elevated
            // (e.g. via MoeFlyoutElevated Task Scheduler ONLOGON before explorer.exe finishes starting).
            if wm_taskbar_created != 0 {
                let _ = ChangeWindowMessageFilterEx(
                    daemon_hwnd,
                    wm_taskbar_created,
                    MSGFLT_ALLOW,
                    None,
                );
            }
            let _ = ChangeWindowMessageFilterEx(daemon_hwnd, WM_TRAY_CALLBACK, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(daemon_hwnd, WM_SETTINGCHANGE, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(
                daemon_hwnd,
                WM_DWMCOLORIZATIONCOLORCHANGED,
                MSGFLT_ALLOW,
                None,
            );

            let tray = NativeTray::new(daemon_hwnd);
            if !tray.is_added() {
                let _ = SetTimer(daemon_hwnd, TIMER_TRAY_RETRY, TRAY_RETRY_FAST_MS, None);
            }

            let mut wnd_data = Box::new(DaemonWndData {
                core: Arc::clone(&core),
                flyout,
                tray,
                wm_taskbar_created,
                tray_retry_ticks: 0,
            });
            SetWindowLongPtrW(
                daemon_hwnd,
                GWLP_USERDATA,
                wnd_data.as_mut() as *mut DaemonWndData as isize,
            );

            let core_ready = Arc::clone(&core);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(400));
                core_ready.startup_ready.store(true, Ordering::SeqCst);
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                if post_update {
                    core_ready.open_settings_ui_ext("about", false, true);
                }
            });

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if !core.shutting_down_for_update.load(Ordering::SeqCst) {
                if let Some(mut child) = core.ui_child.lock().take() {
                    let _ = child.kill();
                }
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
                cfg.elevated_auto_start = theme::get_elevated_auto_start();
                serde_json::to_value(cfg).map_err(|e| e.to_string())
            }
            IpcCommand::SaveConfig(mut next) => {
                next.sanitize();
                let (prev_auto, prev_elev) = {
                    let cur = core.config.read();
                    (cur.auto_start, cur.elevated_auto_start)
                };
                if next.elevated_auto_start != prev_elev {
                    theme::set_elevated_auto_start(next.elevated_auto_start)?;
                    if next.elevated_auto_start {
                        next.auto_start = false;
                    }
                } else if next.auto_start != prev_auto {
                    theme::set_auto_start(next.auto_start)?;
                }

                next.save()?;
                sync_keyboard_settings(&next);
                core.brightness.set_enabled(next.brightness_enabled);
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
                core.enqueue_flyout(FlyoutContent::Volume(vol), true);
                Ok(serde_json::Value::Null)
            }
            IpcCommand::PreviewLock { key, is_on } => {
                let kind = match key.as_str() {
                    "numLock" => LockKeyKind::NumLock,
                    "scrollLock" => LockKeyKind::ScrollLock,
                    "insert" => LockKeyKind::Insert,
                    _ => LockKeyKind::CapsLock,
                };
                core.enqueue_flyout(FlyoutContent::LockKey(LockKeyEvent { key: kind, is_on }), true);
                Ok(serde_json::Value::Null)
            }
            IpcCommand::PreviewMic => {
                let mic = core.audio.get_mic_state();
                core.enqueue_flyout(FlyoutContent::Microphone(mic), true);
                Ok(serde_json::Value::Null)
            }
            IpcCommand::PreviewBrightness => {
                let br = core.brightness.get_state();
                let preview = if br.available {
                    br
                } else {
                    BrightnessState {
                        level: 70,
                        available: true,
                    }
                };
                core.enqueue_flyout(FlyoutContent::Brightness(preview), true);
                Ok(serde_json::Value::Null)
            }
            IpcCommand::PreviewMedia => {
                let core_m = Arc::clone(core);
                thread::spawn(move || {
                    let state = media::query_current_media().unwrap_or(MediaState {
                        title: "MoeFlyout Media Preview".to_string(),
                        artist: "No active media session".to_string(),
                        is_playing: true,
                        thumbnail_bytes: None,
                    });
                    core_m.enqueue_flyout(FlyoutContent::Media(state), true);
                });
                Ok(serde_json::Value::Null)
            }
            IpcCommand::ConsumeUiNav => {
                let nav = core.pending_ui_nav.lock().take();
                serde_json::to_value(nav).map_err(|e| e.to_string())
            }
            IpcCommand::ShutdownDaemon => {
                core.shutting_down_for_update.store(true, Ordering::SeqCst);
                core.request_shutdown();
                Ok(serde_json::Value::Null)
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
            data.tray_retry_ticks = 0;
            if data.tray.re_add() {
                let _ = KillTimer(hwnd, TIMER_TRAY_RETRY);
            } else {
                let _ = SetTimer(hwnd, TIMER_TRAY_RETRY, TRAY_RETRY_FAST_MS, None);
            }
            return LRESULT(0);
        }

        match msg {
            WM_TIMER if wparam.0 == TIMER_TRAY_RETRY => {
                if data.tray.add() {
                    let _ = KillTimer(hwnd, TIMER_TRAY_RETRY);
                    data.tray_retry_ticks = 0;
                } else {
                    data.tray_retry_ticks = data.tray_retry_ticks.saturating_add(1);
                    if data.tray_retry_ticks == 30 {
                        let _ = SetTimer(hwnd, TIMER_TRAY_RETRY, TRAY_RETRY_SLOW_MS, None);
                    }
                }
                LRESULT(0)
            }
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
                let cfg = data.core.config.read().clone();
                let sys = theme::get_system_theme();
                data.flyout.refresh_theme(cfg, sys);
                LRESULT(0)
            }
            WM_SHUTDOWN_DAEMON => {
                data.tray.remove();
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_SHOW_FLYOUT => {
                let item_opt = data.core.pending.lock().pop_front();
                if let Some(item) = item_opt {
                    let cfg = data.core.config.read().clone();
                    let mut force_compact = false;
                    if !item.bypass_fullscreen && is_fullscreen_active() {
                        match cfg.fullscreen_mode.as_str() {
                            "hide" => return LRESULT(0),
                            "compact" => force_compact = true,
                            _ => {}
                        }
                    }
                    let sys = theme::get_system_theme();
                    data.flyout.show(item.content, cfg, sys, force_compact);
                }
                LRESULT(0)
            }
            WM_TRAY_CALLBACK => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP {
                    let vol = data.core.audio.get_state();
                    data.core.enqueue_flyout(FlyoutContent::Volume(vol), true);
                } else if ev == WM_LBUTTONDBLCLK {
                    data.core.open_settings_ui("general", false);
                } else if ev == WM_RBUTTONUP {
                    let mut cfg = data.core.config.read().clone();
                    cfg.auto_start = theme::get_auto_start();
                    cfg.elevated_auto_start = theme::get_elevated_auto_start();
                    let devices = data.core.audio.list_output_devices();

                    if let Some(cmd) = data.tray.show_context_menu(&cfg, &devices) {
                        if cmd >= CMD_DEVICE_BASE {
                            let idx = (cmd - CMD_DEVICE_BASE) as usize;
                            if let Some(dev) = devices.get(idx) {
                                if !dev.is_default {
                                    let _ = data.core.audio.set_default_output_device(dev.id.clone());
                                }
                            }
                        } else {
                            match cmd {
                                CMD_OPEN_SETTINGS => data.core.open_settings_ui("general", false),
                                CMD_CHECK_UPDATE => data.core.open_settings_ui("about", true),
                                CMD_OPEN_ABOUT => data.core.open_settings_ui("about", false),
                                CMD_TOGGLE_MIC => {
                                    let mic = data.core.audio.toggle_mic_mute();
                                    data.core
                                        .enqueue_flyout(FlyoutContent::Microphone(mic), true);
                                }
                                CMD_PREVIEW_VOLUME => {
                                    let vol = data.core.audio.get_state();
                                    data.core.enqueue_flyout(FlyoutContent::Volume(vol), true);
                                }
                                CMD_PREVIEW_LOCK => {
                                    data.core.enqueue_flyout(
                                        FlyoutContent::LockKey(LockKeyEvent {
                                            key: LockKeyKind::CapsLock,
                                            is_on: true,
                                        }),
                                        true,
                                    );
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
pub fn run_daemon(_post_update: bool) {}
