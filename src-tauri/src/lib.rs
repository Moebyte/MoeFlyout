mod audio;
mod config;
mod keyboard;
mod theme;
mod window;

use audio::{AudioController, VolumeState};
use config::AppConfig;
use keyboard::{KeyboardEvent, LockKeyEvent, LockKeyKind};
use parking_lot::RwLock;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use theme::SystemTheme;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FlyoutContent {
    Volume(VolumeState),
    LockKey(LockKeyEvent),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    pub version: String,
    pub config_path: String,
    pub is_portable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlyoutPayload {
    pub seq: u64,
    pub content: FlyoutContent,
    pub theme: SystemTheme,
    pub config: AppConfig,
}

pub struct AppState {
    pub config: RwLock<AppConfig>,
    pub audio: AudioController,
    pub flyout_hover: AtomicBool,
    pub hide_gen: AtomicU64,
    pub event_seq: AtomicU64,
    pub last_volume_emit_ms: AtomicU64,
    pub startup_ready: AtomicBool,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn resolve_is_dark(cfg: &AppConfig, sys: &SystemTheme) -> bool {
    cfg.theme == "dark" || (cfg.theme == "system" && sys.is_dark)
}

impl AppState {
    fn flyout_dimensions(config: &AppConfig, content: &FlyoutContent) -> (f64, f64) {
        match content {
            FlyoutContent::Volume(_) => {
                if config.compact_mode {
                    (230.0, 48.0)
                } else if config.volume_show_device_name {
                    (272.0, 72.0)
                } else {
                    (256.0, 58.0)
                }
            }
            FlyoutContent::LockKey(_) => {
                if config.compact_mode {
                    (202.0, 58.0)
                } else {
                    (228.0, 68.0)
                }
            }
        }
    }
}

fn schedule_auto_hide(app: AppHandle, delay_ms: u64) {
    let state = app.state::<Arc<AppState>>();
    let gen = state.hide_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let state_arc = Arc::clone(&state);

    thread::spawn(move || {
        thread::sleep(Duration::from_millis(delay_ms));
        if state_arc.hide_gen.load(Ordering::SeqCst) != gen {
            return;
        }
        if state_arc.flyout_hover.load(Ordering::SeqCst) {
            return;
        }

        let animate = state_arc.config.read().enable_animations;
        if let Some(win) = app.get_webview_window("flyout") {
            let _ = win.emit("flyout:closing", gen);
        }

        if animate {
            thread::sleep(Duration::from_millis(150));
        }

        if state_arc.hide_gen.load(Ordering::SeqCst) == gen
            && !state_arc.flyout_hover.load(Ordering::SeqCst)
        {
            if let Some(win) = app.get_webview_window("flyout") {
                window::hide_flyout_window(&win);
            }
        }
    });
}

fn trigger_flyout(app: &AppHandle, content: FlyoutContent) {
    let state = app.state::<Arc<AppState>>();
    if matches!(content, FlyoutContent::Volume(_)) {
        state
            .last_volume_emit_ms
            .store(now_millis(), Ordering::SeqCst);
    }
    let cfg = state.config.read().clone();
    let sys_theme = theme::get_system_theme();
    let is_dark = resolve_is_dark(&cfg, &sys_theme);
    let seq = state.event_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let (w, h) = AppState::flyout_dimensions(&cfg, &content);

    let payload = FlyoutPayload {
        seq,
        content,
        theme: sys_theme,
        config: cfg.clone(),
    };

    if let Some(win) = app.get_webview_window("flyout") {
        let _ = win.emit("flyout:show", &payload);
        window::position_and_show_flyout(&win, &cfg, is_dark, w, h);
    }

    schedule_auto_hide(app.clone(), cfg.duration_ms);
}

fn open_settings_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let state = app.state::<Arc<AppState>>();
        let cfg = state.config.read().clone();
        let sys = theme::get_system_theme();
        window::apply_dark_mode_titlebar(&win, resolve_is_dark(&cfg, &sys));
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.emit("settings:refresh", ());
    }
}

#[tauri::command]
fn get_config(state: tauri::State<'_, Arc<AppState>>) -> AppConfig {
    let mut cfg = state.config.read().clone();
    cfg.auto_start = theme::get_auto_start();
    cfg
}

#[tauri::command]
fn get_runtime_info() -> RuntimeInfo {
    RuntimeInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        config_path: AppConfig::config_path().to_string_lossy().to_string(),
        is_portable: AppConfig::is_portable(),
    }
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Only http/https URLs are allowed".to_string());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open URL: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn get_system_theme() -> SystemTheme {
    theme::get_system_theme()
}

#[tauri::command]
fn get_volume_state(state: tauri::State<'_, Arc<AppState>>) -> VolumeState {
    state.audio.get_state()
}

#[tauri::command]
fn set_volume(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    level: u32,
) -> Result<(), String> {
    state.audio.set_volume(level.min(100));
    let dur = state.config.read().duration_ms;
    schedule_auto_hide(app, dur);
    Ok(())
}

#[tauri::command]
fn step_volume(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    delta: i32,
) -> Result<(), String> {
    state.audio.step_volume(delta);
    let dur = state.config.read().duration_ms;
    schedule_auto_hide(app, dur);
    Ok(())
}

#[tauri::command]
fn toggle_mute(app: AppHandle, state: tauri::State<'_, Arc<AppState>>) -> Result<(), String> {
    state.audio.toggle_mute();
    let dur = state.config.read().duration_ms;
    schedule_auto_hide(app, dur);
    Ok(())
}

#[tauri::command]
fn set_flyout_hover(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    hovered: bool,
) {
    state.flyout_hover.store(hovered, Ordering::SeqCst);
    if hovered {
        state.hide_gen.fetch_add(1, Ordering::SeqCst);
    } else {
        let dur = state.config.read().duration_ms.min(1100);
        schedule_auto_hide(app, dur);
    }
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    mut new_config: AppConfig,
) -> Result<AppConfig, String> {
    new_config.sanitize();
    let prev_auto_start = state.config.read().auto_start;
    if new_config.auto_start != prev_auto_start {
        theme::set_auto_start(new_config.auto_start)?;
    }
    new_config.save()?;
    keyboard::set_intercept_volume_keys(
        new_config.volume_enabled && new_config.intercept_volume_keys,
    );
    *state.config.write() = new_config.clone();

    if let Some(win) = app.get_webview_window("settings") {
        let sys = theme::get_system_theme();
        window::apply_dark_mode_titlebar(&win, resolve_is_dark(&new_config, &sys));
    }

    let _ = app.emit("config:updated", &new_config);
    Ok(new_config)
}

#[tauri::command]
fn preview_volume_flyout(app: AppHandle, state: tauri::State<'_, Arc<AppState>>) {
    let vol = state.audio.get_state();
    trigger_flyout(&app, FlyoutContent::Volume(vol));
}

#[tauri::command]
fn preview_lock_flyout(app: AppHandle, key: Option<String>, is_on: Option<bool>) {
    let kind = match key.as_deref() {
        Some("numLock") => LockKeyKind::NumLock,
        Some("scrollLock") => LockKeyKind::ScrollLock,
        Some("insert") => LockKeyKind::Insert,
        _ => LockKeyKind::CapsLock,
    };
    trigger_flyout(
        &app,
        FlyoutContent::LockKey(LockKeyEvent {
            key: kind,
            is_on: is_on.unwrap_or(true),
        }),
    );
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let mut initial_config = AppConfig::load();
            initial_config.auto_start = theme::get_auto_start();
            keyboard::set_intercept_volume_keys(
                initial_config.volume_enabled && initial_config.intercept_volume_keys,
            );

            let sys_theme = theme::get_system_theme();
            let initial_dark = resolve_is_dark(&initial_config, &sys_theme);

            let handle_for_audio = app.handle().clone();
            let audio = AudioController::start(move |vol_state| {
                let state = handle_for_audio.state::<Arc<AppState>>();
                if !state.startup_ready.load(Ordering::SeqCst) {
                    return;
                }
                if !state.config.read().volume_enabled {
                    return;
                }
                trigger_flyout(&handle_for_audio, FlyoutContent::Volume(vol_state));
            });

            let app_state = Arc::new(AppState {
                config: RwLock::new(initial_config.clone()),
                audio,
                flyout_hover: AtomicBool::new(false),
                hide_gen: AtomicU64::new(0),
                event_seq: AtomicU64::new(0),
                last_volume_emit_ms: AtomicU64::new(0),
                startup_ready: AtomicBool::new(false),
            });

            app.manage(Arc::clone(&app_state));

            // 1. Frameless transparent Flyout window with native Win11 Acrylic & rounded shadow
            let flyout_window = WebviewWindowBuilder::new(
                app,
                "flyout",
                WebviewUrl::App("index.html#flyout".into()),
            )
            .title("MoeFlyout")
            .inner_size(248.0, 54.0)
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .visible(false)
            .focused(false)
            .build()?;

            window::configure_flyout_window(&flyout_window, initial_dark);

            // 2. Settings window (hidden initially; closing hides it to tray)
            let settings_window = WebviewWindowBuilder::new(
                app,
                "settings",
                WebviewUrl::App("index.html#settings".into()),
            )
            .title("MoeFlyout 设置")
            .inner_size(820.0, 610.0)
            .min_inner_size(680.0, 500.0)
            .center()
            .resizable(true)
            .visible(false)
            .build()?;

            window::apply_dark_mode_titlebar(&settings_window, initial_dark);

            let settings_win_clone = settings_window.clone();
            settings_window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = settings_win_clone.hide();
                }
            });

            // 3. System Tray icon & menu
            let is_zh = initial_config.language == "zh";
            let item_settings = MenuItem::with_id(
                app,
                "open_settings",
                if is_zh { "打开设置" } else { "Settings" },
                true,
                None::<&str>,
            )?;
            let item_preview_vol = MenuItem::with_id(
                app,
                "preview_volume",
                if is_zh {
                    "预览音量弹窗"
                } else {
                    "Preview Volume Flyout"
                },
                true,
                None::<&str>,
            )?;
            let item_preview_lock = MenuItem::with_id(
                app,
                "preview_lock",
                if is_zh {
                    "预览锁定键弹窗"
                } else {
                    "Preview Lock Key Flyout"
                },
                true,
                None::<&str>,
            )?;
            let item_autostart = CheckMenuItem::with_id(
                app,
                "toggle_autostart",
                if is_zh { "开机自启" } else { "Launch at Startup" },
                true,
                initial_config.auto_start,
                None::<&str>,
            )?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let item_quit = MenuItem::with_id(
                app,
                "quit",
                if is_zh { "退出 MoeFlyout" } else { "Quit MoeFlyout" },
                true,
                None::<&str>,
            )?;

            let tray_menu = Menu::with_items(
                app,
                &[
                    &item_settings,
                    &item_preview_vol,
                    &item_preview_lock,
                    &sep1,
                    &item_autostart,
                    &sep2,
                    &item_quit,
                ],
            )?;

            let icon_bytes = include_bytes!("../icons/32x32.png");
            let tray_icon_img = tauri::image::Image::from_bytes(icon_bytes)?;

            let autostart_item_clone = item_autostart.clone();
            let _tray = TrayIconBuilder::with_id("main-tray")
                .icon(tray_icon_img)
                .tooltip("MoeFlyout")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open_settings" => open_settings_window(app),
                    "preview_volume" => {
                        let st = app.state::<Arc<AppState>>();
                        let vol = st.audio.get_state();
                        trigger_flyout(app, FlyoutContent::Volume(vol));
                    }
                    "preview_lock" => {
                        trigger_flyout(
                            app,
                            FlyoutContent::LockKey(LockKeyEvent {
                                key: LockKeyKind::CapsLock,
                                is_on: true,
                            }),
                        );
                    }
                    "toggle_autostart" => {
                        let st = app.state::<Arc<AppState>>();
                        let next = !st.config.read().auto_start;
                        if theme::set_auto_start(next).is_ok() {
                            let mut cfg = st.config.write();
                            cfg.auto_start = next;
                            let _ = cfg.save();
                            let _ = autostart_item_clone.set_checked(next);
                            let _ = app.emit("config:updated", cfg.clone());
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } => {
                        let app = tray.app_handle();
                        let st = app.state::<Arc<AppState>>();
                        let vol = st.audio.get_state();
                        trigger_flyout(app, FlyoutContent::Volume(vol));
                    }
                    TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        open_settings_window(tray.app_handle());
                    }
                    _ => {}
                })
                .build(app)?;

            // 4. Start global keyboard listener (Lock Keys + Intercepted Volume Keys)
            let handle_for_kb = app.handle().clone();
            keyboard::start_keyboard_listener(move |ev| {
                let state = handle_for_kb.state::<Arc<AppState>>();
                if !state.startup_ready.load(Ordering::SeqCst) {
                    return;
                }
                let cfg = state.config.read().clone();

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
                            KeyboardEvent::VolumeStepUp => state.audio.step_volume(step),
                            KeyboardEvent::VolumeStepDown => state.audio.step_volume(-step),
                            KeyboardEvent::VolumeMuteToggle => state.audio.toggle_mute(),
                            _ => {}
                        }
                        // Fallback trigger if already clamped at 0% or 100% (Core Audio won't emit OnNotify)
                        let app_cloned = handle_for_kb.clone();
                        thread::spawn(move || {
                            thread::sleep(Duration::from_millis(45));
                            let st = app_cloned.state::<Arc<AppState>>();
                            let last_emit = st.last_volume_emit_ms.load(Ordering::SeqCst);
                            if last_emit + 15 < pressed_at {
                                let vol = st.audio.get_state();
                                trigger_flyout(&app_cloned, FlyoutContent::Volume(vol));
                            }
                        });
                    }
                    KeyboardEvent::VolumeKeyPassive => {
                        if !cfg.volume_enabled {
                            return;
                        }
                        let app_cloned = handle_for_kb.clone();
                        let pressed_at = now_millis();
                        thread::spawn(move || {
                            thread::sleep(Duration::from_millis(45));
                            let st = app_cloned.state::<Arc<AppState>>();
                            let last_emit = st.last_volume_emit_ms.load(Ordering::SeqCst);
                            if last_emit + 20 < pressed_at {
                                let vol = st.audio.get_state();
                                trigger_flyout(&app_cloned, FlyoutContent::Volume(vol));
                            }
                        });
                    }
                    KeyboardEvent::LockKey(lock_ev) => {
                        if !cfg.lock_keys_enabled {
                            return;
                        }
                        let key_allowed = match lock_ev.key {
                            LockKeyKind::CapsLock => cfg.lock_caps,
                            LockKeyKind::NumLock => cfg.lock_num,
                            LockKeyKind::ScrollLock => cfg.lock_scroll,
                            LockKeyKind::Insert => cfg.lock_insert,
                        };
                        if !key_allowed {
                            return;
                        }
                        if cfg.lock_only_when_on && !lock_ev.is_on {
                            return;
                        }
                        trigger_flyout(&handle_for_kb, FlyoutContent::LockKey(lock_ev));
                    }
                }
            });

            let ready_state = Arc::clone(&app_state);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(450));
                ready_state.startup_ready.store(true, Ordering::SeqCst);
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            get_runtime_info,
            open_external_url,
            get_system_theme,
            get_volume_state,
            set_volume,
            step_volume,
            toggle_mute,
            set_flyout_hover,
            preview_volume_flyout,
            preview_lock_flyout,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MoeFlyout");
}
