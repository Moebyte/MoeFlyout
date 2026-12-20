//! On-demand Tauri v2 Settings UI (`--ui --ipc-port <port> --ipc-token <token>`).
//! Closing this window terminates the entire `--ui` process, freeing 100% of WebView2 RAM.

use crate::config::AppConfig;
use crate::ipc::{IpcClient, IpcCommand, RuntimeInfo, UiNavRequest};
use crate::theme::{self, SystemTheme};
use crate::updater::{self, UpdateInstallResult};
use crate::window;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

struct UiState {
    ipc: Option<IpcClient>,
}

fn resolve_is_dark(cfg: &AppConfig, sys: &SystemTheme) -> bool {
    cfg.theme == "dark" || (cfg.theme == "system" && sys.is_dark)
}

#[tauri::command]
fn get_config(state: tauri::State<'_, UiState>) -> Result<AppConfig, String> {
    if let Some(ref ipc) = state.ipc {
        let val = ipc.call(IpcCommand::GetConfig)?;
        serde_json::from_value(val).map_err(|e| e.to_string())
    } else {
        let mut cfg = AppConfig::load();
        cfg.auto_start = theme::get_auto_start();
        cfg.elevated_auto_start = theme::get_elevated_auto_start();
        Ok(cfg)
    }
}

#[tauri::command]
fn save_config(
    app: tauri::AppHandle,
    state: tauri::State<'_, UiState>,
    mut new_config: AppConfig,
) -> Result<AppConfig, String> {
    new_config.sanitize();
    let saved: AppConfig = if let Some(ref ipc) = state.ipc {
        let val = ipc.call(IpcCommand::SaveConfig(new_config))?;
        serde_json::from_value(val).map_err(|e| e.to_string())?
    } else {
        let _ = theme::set_auto_start(new_config.auto_start);
        new_config.save()?;
        new_config
    };

    if let Some(win) = app.get_webview_window("settings") {
        let sys = theme::get_system_theme();
        window::apply_dark_mode_titlebar(&win, resolve_is_dark(&saved, &sys));
    }

    Ok(saved)
}

#[tauri::command]
fn get_runtime_info(state: tauri::State<'_, UiState>) -> Result<RuntimeInfo, String> {
    if let Some(ref ipc) = state.ipc {
        let val = ipc.call(IpcCommand::GetRuntimeInfo)?;
        serde_json::from_value(val).map_err(|e| e.to_string())
    } else {
        Ok(RuntimeInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            config_path: AppConfig::config_path().to_string_lossy().to_string(),
            is_portable: AppConfig::is_portable(),
        })
    }
}

#[tauri::command]
fn get_system_theme() -> SystemTheme {
    theme::get_system_theme()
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
fn preview_volume_flyout(state: tauri::State<'_, UiState>) {
    if let Some(ref ipc) = state.ipc {
        let _ = ipc.call(IpcCommand::PreviewVolume);
    }
}

#[tauri::command]
fn preview_lock_flyout(
    state: tauri::State<'_, UiState>,
    key: Option<String>,
    is_on: Option<bool>,
) {
    if let Some(ref ipc) = state.ipc {
        let _ = ipc.call(IpcCommand::PreviewLock {
            key: key.unwrap_or_else(|| "capsLock".to_string()),
            is_on: is_on.unwrap_or(true),
        });
    }
}

#[tauri::command]
fn preview_mic_flyout(state: tauri::State<'_, UiState>) {
    if let Some(ref ipc) = state.ipc {
        let _ = ipc.call(IpcCommand::PreviewMic);
    }
}

#[tauri::command]
fn preview_brightness_flyout(state: tauri::State<'_, UiState>) {
    if let Some(ref ipc) = state.ipc {
        let _ = ipc.call(IpcCommand::PreviewBrightness);
    }
}

#[tauri::command]
fn preview_media_flyout(state: tauri::State<'_, UiState>) {
    if let Some(ref ipc) = state.ipc {
        let _ = ipc.call(IpcCommand::PreviewMedia);
    }
}

#[tauri::command]
fn consume_ui_nav(state: tauri::State<'_, UiState>) -> Option<UiNavRequest> {
    let ipc = state.ipc.as_ref()?;
    let val = ipc.call(IpcCommand::ConsumeUiNav).ok()?;
    serde_json::from_value(val).ok().flatten()
}

#[tauri::command]
async fn download_and_install_update(
    state: tauri::State<'_, UiState>,
    asset_url: String,
    sha256sums_url: Option<String>,
    asset_name: String,
    is_portable: bool,
    mirror_prefix: Option<String>,
) -> Result<UpdateInstallResult, String> {
    let ipc = state.ipc.clone();
    let mirror = mirror_prefix.unwrap_or_default();

    let result = tauri::async_runtime::spawn_blocking(move || {
        updater::download_verify_and_prepare(
            &asset_url,
            sha256sums_url.as_deref(),
            &asset_name,
            is_portable,
            &mirror,
        )
    })
    .await
    .map_err(|e| format!("Updater task failed: {e}"))??;

    if result.launched {
        // Let the user clearly read the verified status banner for ~1s before gracefully exiting
        // daemon & --ui (bypassing WebView2 app.exit(0) which can deadlock on Windows).
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1000));
            if let Some(ref client) = ipc {
                let _ = client.call(IpcCommand::ShutdownDaemon);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            std::process::exit(0);
        });
    }

    Ok(result)
}

pub fn run_ui(
    port: u16,
    token: String,
    initial_tab: String,
    check_update: bool,
    just_updated: bool,
) {
    let ipc = if port != 0 && !token.is_empty() {
        Some(IpcClient::new(port, token))
    } else {
        None
    };

    let initial_cfg = ipc
        .as_ref()
        .and_then(|c| c.call(IpcCommand::GetConfig).ok())
        .and_then(|v| serde_json::from_value::<AppConfig>(v).ok())
        .unwrap_or_else(AppConfig::load);
    let initial_dark = resolve_is_dark(&initial_cfg, &theme::get_system_theme());
    let mut query_parts = vec![format!("tab={initial_tab}")];
    if check_update {
        query_parts.push("check=1".to_string());
    }
    if just_updated {
        query_parts.push("updated=1".to_string());
    }
    let url_path = format!("index.html#settings?{}", query_parts.join("&"));

    tauri::Builder::default()
        .manage(UiState { ipc })
        .setup(move |app| {
            let settings_window = WebviewWindowBuilder::new(
                app,
                "settings",
                WebviewUrl::App(url_path.into()),
            )
            .title("MoeFlyout 设置")
            .inner_size(840.0, 640.0)
            .min_inner_size(680.0, 520.0)
            .center()
            .resizable(true)
            .visible(true)
            .build()?;

            window::apply_dark_mode_titlebar(&settings_window, initial_dark);

            let app_handle = app.handle().clone();
            settings_window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { .. } = event {
                    app_handle.exit(0);
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            get_runtime_info,
            get_system_theme,
            open_external_url,
            preview_volume_flyout,
            preview_lock_flyout,
            preview_mic_flyout,
            preview_brightness_flyout,
            preview_media_flyout,
            consume_ui_nav,
            download_and_install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MoeFlyout Settings UI");
}
