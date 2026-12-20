use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemTheme {
    pub is_dark: bool,
    pub accent_color: String,
}

#[cfg(windows)]
mod imp {
    use super::SystemTheme;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const APP_VALUE_NAME: &str = "MoeFlyout";
    const ELEVATED_TASK_NAME: &str = "MoeFlyoutElevated";
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
        let subkey_w = to_wide(subkey);
        let value_w = to_wide(value_name);
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return None;
            }
            let mut data: u32 = 0;
            let mut data_len = std::mem::size_of::<u32>() as u32;
            let mut value_type = REG_VALUE_TYPE::default();
            let res = RegQueryValueExW(
                hkey,
                PCWSTR(value_w.as_ptr()),
                None,
                Some(&mut value_type),
                Some(&mut data as *mut u32 as *mut u8),
                Some(&mut data_len),
            );
            let _ = RegCloseKey(hkey);
            if res.is_ok() && value_type == REG_DWORD {
                Some(data)
            } else {
                None
            }
        }
    }

    pub fn get_system_theme() -> SystemTheme {
        let light_theme = read_hkcu_dword(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            "AppsUseLightTheme",
        )
        .unwrap_or(0);
        let is_dark = light_theme == 0;

        let accent_color = read_hkcu_dword("Software\\Microsoft\\Windows\\DWM", "AccentColor")
            .map(|abgr| {
                let r = (abgr & 0xFF) as u8;
                let g = ((abgr >> 8) & 0xFF) as u8;
                let b = ((abgr >> 16) & 0xFF) as u8;
                format!("#{r:02x}{g:02x}{b:02x}")
            })
            .unwrap_or_else(|| "#0078d4".to_string());

        SystemTheme {
            is_dark,
            accent_color,
        }
    }

    pub fn get_auto_start() -> bool {
        let subkey_w = to_wide(RUN_SUBKEY);
        let value_w = to_wide(APP_VALUE_NAME);
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let mut data_len: u32 = 0;
            let res = RegQueryValueExW(
                hkey,
                PCWSTR(value_w.as_ptr()),
                None,
                None,
                None,
                Some(&mut data_len),
            );
            let _ = RegCloseKey(hkey);
            res.is_ok() && data_len > 0
        }
    }

    pub fn set_auto_start(enabled: bool) -> Result<(), String> {
        let subkey_w = to_wide(RUN_SUBKEY);
        let value_w = to_wide(APP_VALUE_NAME);
        unsafe {
            let mut hkey = HKEY::default();
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
            .ok()
            .map_err(|e| format!("Failed to open Run registry key: {e}"))?;

            let result = if enabled {
                let exe = std::env::current_exe()
                    .map_err(|e| format!("Failed to get current exe path: {e}"))?;
                let cmd = format!("\"{}\"", exe.display());
                let cmd_w = to_wide(&cmd);
                let bytes = std::slice::from_raw_parts(
                    cmd_w.as_ptr() as *const u8,
                    cmd_w.len() * std::mem::size_of::<u16>(),
                );
                RegSetValueExW(hkey, PCWSTR(value_w.as_ptr()), 0, REG_SZ, Some(bytes))
                    .ok()
                    .map_err(|e| format!("Failed to write auto-start registry value: {e}"))
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(value_w.as_ptr()));
                Ok(())
            };

            let _ = RegCloseKey(hkey);
            result
        }
    }

    pub fn get_elevated_auto_start() -> bool {
        Command::new("schtasks")
            .args(["/Query", "/TN", ELEVATED_TASK_NAME])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    /// Creates or deletes an elevated ONLOGON scheduled task via UAC-prompted `schtasks`.
    /// Uses an explicit task XML so MoeFlyout starts cleanly on batteries, never gets killed
    /// after 72h (`PT0S`), and waits 2s at logon for `explorer.exe` to initialize the taskbar.
    pub fn set_elevated_auto_start(enabled: bool) -> Result<(), String> {
        let params = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to get current exe path: {e}"))?;
            // Remove regular HKCU Run entry to avoid double-launch on sign-in
            let _ = set_auto_start(false);
            let exe_escaped = xml_escape(&exe.to_string_lossy());
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>MoeFlyout Elevated Startup</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <Delay>PT2S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe_escaped}"</Command>
    </Exec>
  </Actions>
</Task>
"#
            );
            let xml_path = std::env::temp_dir().join("MoeFlyoutElevated.xml");
            // Task Scheduler expects UTF-16LE with BOM for UTF-16 declared XML
            let mut bytes = vec![0xFFu8, 0xFEu8];
            for unit in xml.encode_utf16() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            std::fs::write(&xml_path, bytes)
                .map_err(|e| format!("Failed to write task XML: {e}"))?;
            format!(
                "/Create /TN \"{ELEVATED_TASK_NAME}\" /XML \"{}\" /F",
                xml_path.display()
            )
        } else {
            format!("/Delete /TN \"{ELEVATED_TASK_NAME}\" /F")
        };

        let verb_w = to_wide("runas");
        let file_w = to_wide("schtasks.exe");
        let params_w = to_wide(&params);

        let ret = unsafe {
            ShellExecuteW(
                HWND::default(),
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(file_w.as_ptr()),
                PCWSTR(params_w.as_ptr()),
                PCWSTR::null(),
                SW_HIDE,
            )
        };
        if (ret.0 as isize) <= 32 {
            return Err("Elevated task update was cancelled or denied by UAC".to_string());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::SystemTheme;

    pub fn get_system_theme() -> SystemTheme {
        SystemTheme {
            is_dark: true,
            accent_color: "#0078d4".to_string(),
        }
    }

    pub fn get_auto_start() -> bool {
        false
    }

    pub fn set_auto_start(_enabled: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn get_elevated_auto_start() -> bool {
        false
    }

    pub fn set_elevated_auto_start(_enabled: bool) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{
    get_auto_start, get_elevated_auto_start, get_system_theme, set_auto_start,
    set_elevated_auto_start,
};
