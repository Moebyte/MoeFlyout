use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_true")]
    pub follow_accent_color: bool,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub elevated_auto_start: bool,
    #[serde(default = "default_update_repo")]
    pub update_repo: String,
    #[serde(default)]
    pub update_mirror: String,

    // Flyout appearance & placement
    #[serde(default = "default_position")]
    pub flyout_position: String,
    #[serde(default)]
    pub offset_x: i32,
    #[serde(default = "default_offset_y")]
    pub offset_y: i32,
    #[serde(default = "default_duration_ms")]
    pub duration_ms: u64,
    #[serde(default)]
    pub compact_mode: bool,
    #[serde(default = "default_flyout_scale")]
    pub flyout_scale: u16,
    #[serde(default = "default_volume_width")]
    pub volume_width: u16,
    #[serde(default = "default_volume_height")]
    pub volume_height: u16,
    #[serde(default = "default_lock_width")]
    pub lock_width: u16,
    #[serde(default = "default_lock_height")]
    pub lock_height: u16,
    #[serde(default = "default_font_size")]
    pub font_size: u16,
    #[serde(default = "default_true")]
    pub enable_animations: bool,
    #[serde(default)]
    pub follow_cursor_monitor: bool,
    #[serde(default = "default_fullscreen_mode")]
    pub fullscreen_mode: String,

    // Volume flyout settings
    #[serde(default = "default_true")]
    pub volume_enabled: bool,
    #[serde(default = "default_true")]
    pub intercept_volume_keys: bool,
    #[serde(default)]
    pub volume_show_device_name: bool,
    #[serde(default = "default_scroll_step")]
    pub volume_scroll_step: u8,

    // Lock keys flyout settings
    #[serde(default = "default_true")]
    pub lock_keys_enabled: bool,
    #[serde(default = "default_true")]
    pub lock_caps: bool,
    #[serde(default = "default_true")]
    pub lock_num: bool,
    #[serde(default = "default_true")]
    pub lock_scroll: bool,
    #[serde(default)]
    pub lock_insert: bool,
    #[serde(default)]
    pub lock_only_when_on: bool,

    // Microphone mute hotkey & flyout
    #[serde(default = "default_true")]
    pub mic_mute_enabled: bool,
    #[serde(default = "default_mic_hotkey")]
    pub mic_mute_hotkey: String,

    // Screen brightness flyout (laptop / internal panel)
    #[serde(default = "default_true")]
    pub brightness_enabled: bool,

    // Optional ultra-light Direct2D media flyout (WinRT GSMTC, zero WebView2)
    #[serde(default)]
    pub media_enabled: bool,
}

fn default_language() -> String {
    "zh".to_string()
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_update_repo() -> String {
    "Moebyte/MoeFlyout".to_string()
}

fn default_position() -> String {
    "bottom-center".to_string()
}

fn default_offset_y() -> i32 {
    16
}

fn default_duration_ms() -> u64 {
    2200
}

fn default_scroll_step() -> u8 {
    2
}

fn default_flyout_scale() -> u16 {
    100
}

fn default_volume_width() -> u16 {
    256
}

fn default_volume_height() -> u16 {
    58
}

fn default_lock_width() -> u16 {
    212
}

fn default_lock_height() -> u16 {
    60
}

fn default_font_size() -> u16 {
    15
}

fn default_fullscreen_mode() -> String {
    "allow".to_string()
}

fn default_mic_hotkey() -> String {
    "ctrl+alt+m".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: default_language(),
            theme: default_theme(),
            follow_accent_color: true,
            auto_start: false,
            elevated_auto_start: false,
            update_repo: default_update_repo(),
            update_mirror: String::new(),
            flyout_position: default_position(),
            offset_x: 0,
            offset_y: default_offset_y(),
            duration_ms: default_duration_ms(),
            compact_mode: false,
            flyout_scale: default_flyout_scale(),
            volume_width: default_volume_width(),
            volume_height: default_volume_height(),
            lock_width: default_lock_width(),
            lock_height: default_lock_height(),
            font_size: default_font_size(),
            enable_animations: true,
            follow_cursor_monitor: false,
            fullscreen_mode: default_fullscreen_mode(),
            volume_enabled: true,
            intercept_volume_keys: true,
            volume_show_device_name: false,
            volume_scroll_step: default_scroll_step(),
            lock_keys_enabled: true,
            lock_caps: true,
            lock_num: true,
            lock_scroll: true,
            lock_insert: false,
            lock_only_when_on: false,
            mic_mute_enabled: true,
            mic_mute_hotkey: default_mic_hotkey(),
            brightness_enabled: true,
            media_enabled: false,
        }
    }
}

impl AppConfig {
    pub fn is_portable() -> bool {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join("portable.txt").exists()
                    || dir.join(".portable").exists()
                    || dir.join("config.toml").exists()
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn config_path() -> PathBuf {
        if Self::is_portable() {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    return dir.join("config.toml");
                }
            }
        }
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("MoeFlyout").join("config.toml")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = toml::from_str::<AppConfig>(&content) {
                cfg.sanitize();
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn sanitize(&mut self) {
        self.duration_ms = self.duration_ms.clamp(800, 8000);
        self.offset_x = self.offset_x.clamp(-500, 500);
        self.offset_y = self.offset_y.clamp(-500, 500);
        self.volume_scroll_step = self.volume_scroll_step.clamp(1, 20);
        self.flyout_scale = self.flyout_scale.clamp(70, 180);
        self.volume_width = self.volume_width.clamp(180, 520);
        self.volume_height = self.volume_height.clamp(40, 140);
        self.lock_width = self.lock_width.clamp(160, 480);
        self.lock_height = self.lock_height.clamp(44, 140);
        self.font_size = self.font_size.clamp(10, 28);

        if self.update_repo.trim().is_empty() {
            self.update_repo = default_update_repo();
        }
        self.update_mirror = self.update_mirror.trim().trim_end_matches('/').to_string();
        if !matches!(
            self.flyout_position.as_str(),
            "top-left"
                | "top-center"
                | "top-right"
                | "bottom-left"
                | "bottom-center"
                | "bottom-right"
        ) {
            self.flyout_position = default_position();
        }
        if !matches!(self.theme.as_str(), "system" | "dark" | "light") {
            self.theme = default_theme();
        }
        if !matches!(self.language.as_str(), "zh" | "en") {
            self.language = default_language();
        }
        if !matches!(self.fullscreen_mode.as_str(), "allow" | "compact" | "hide") {
            self.fullscreen_mode = default_fullscreen_mode();
        }
        if !matches!(
            self.mic_mute_hotkey.as_str(),
            "ctrl+alt+m" | "ctrl+shift+m" | "alt+m" | "pause" | "none"
        ) {
            self.mic_mute_hotkey = default_mic_hotkey();
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let serialized =
            toml::to_string_pretty(self).map_err(|e| format!("Failed to serialize config: {e}"))?;
        fs::write(&path, serialized).map_err(|e| format!("Failed to write config: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_out_of_bounds_values() {
        let mut cfg = AppConfig::default();
        cfg.duration_ms = 100;
        cfg.flyout_scale = 500;
        cfg.volume_width = 10;
        cfg.font_size = 99;
        cfg.flyout_position = "invalid".into();
        cfg.fullscreen_mode = "weird".into();
        cfg.mic_mute_hotkey = "unknown".into();
        cfg.update_repo = "   ".into();

        cfg.sanitize();

        assert_eq!(cfg.duration_ms, 800);
        assert_eq!(cfg.flyout_scale, 180);
        assert_eq!(cfg.volume_width, 180);
        assert_eq!(cfg.font_size, 28);
        assert_eq!(cfg.flyout_position, "bottom-center");
        assert_eq!(cfg.fullscreen_mode, "allow");
        assert_eq!(cfg.mic_mute_hotkey, "ctrl+alt+m");
        assert_eq!(cfg.update_repo, "Moebyte/MoeFlyout");
    }

    #[test]
    fn legacy_v01_toml_deserializes_with_safe_defaults() {
        let legacy = r#"
            language = "en"
            theme = "dark"
            volumeEnabled = true
            lockCaps = true
        "#;
        let mut cfg: AppConfig = toml::from_str(legacy).expect("parse legacy toml");
        cfg.sanitize();
        assert_eq!(cfg.language, "en");
        assert_eq!(cfg.theme, "dark");
        assert!(cfg.intercept_volume_keys);
        assert!(cfg.mic_mute_enabled);
        assert!(cfg.brightness_enabled);
        assert!(!cfg.media_enabled);
        assert_eq!(cfg.fullscreen_mode, "allow");
        assert_eq!(cfg.lock_width, 212);
        assert_eq!(cfg.lock_height, 60);
        assert_eq!(cfg.font_size, 15);
    }
}
