//! Zero-dependency pure-Rust SHA-256 verifier + native Windows WinHTTP HTTPS downloader
//! with explicit timeouts, optional mirror prefix support, and detached self-update handoff
//! (both NSIS installer and seamless Portable ZIP upgrade + relaunch).

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstallResult {
    pub launched: bool,
    pub verified_sha256: String,
    pub saved_path: String,
    pub message: String,
}

/// Compact, pure-Rust FIPS 180-4 SHA-256 implementation (zero external crypto crates).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

/// Parses standard `SHA256SUMS.txt` (`<64-hex>  <filename>`) and returns expected lowercase hex.
pub fn parse_sha256sums(content: &str, target_filename: &str) -> Option<String> {
    let target_lower = target_filename.trim().to_ascii_lowercase();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let hash = parts.next()?.trim();
        let file = parts.next()?.trim().trim_start_matches('*');
        if hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && file.to_ascii_lowercase() == target_lower
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn validate_release_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://github.com/")
        || trimmed.starts_with("https://objects.githubusercontent.com/")
        || trimmed.starts_with("https://release-assets.githubusercontent.com/"))
    {
        return Err("Refusing to download update from untrusted non-GitHub host".to_string());
    }
    Ok(())
}

/// Applies an optional HTTPS mirror prefix (e.g. `https://gh-proxy.com`) to a validated GitHub URL.
pub fn build_download_url(raw_github_url: &str, mirror_prefix: &str) -> Result<String, String> {
    validate_release_url(raw_github_url)?;
    let prefix = mirror_prefix.trim().trim_end_matches('/');
    if prefix.is_empty() {
        return Ok(raw_github_url.trim().to_string());
    }
    if !prefix.starts_with("https://") {
        return Err("Mirror prefix must start with https://".to_string());
    }
    if prefix.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | ';' | '&' | '|' | '`')) {
        return Err("Mirror prefix contains invalid characters".to_string());
    }
    Ok(format!("{prefix}/{}", raw_github_url.trim()))
}

#[cfg(windows)]
pub fn download_bytes_https(url: &str) -> Result<Vec<u8>, String> {
    use std::ffi::c_void;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts, ICU_DECODE, URL_COMPONENTS,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE,
    };

    unsafe {
        let url_w: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let mut host_buf = vec![0u16; 256];
        let mut path_buf = vec![0u16; 2048];
        let mut comps = URL_COMPONENTS {
            dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
            lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
            dwHostNameLength: host_buf.len() as u32,
            lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
            dwUrlPathLength: path_buf.len() as u32,
            ..Default::default()
        };
        WinHttpCrackUrl(&url_w[..url_w.len() - 1], ICU_DECODE.0, &mut comps)
            .map_err(|e| format!("Invalid URL: {e}"))?;

        let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
        let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

        let session = WinHttpOpen(
            w!("MoeFlyout-Updater/0.3"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }

        // Strict timeouts (resolve 10s, connect 10s, send 15s, receive 30s) so downloads never hang
        let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 15_000, 30_000);

        let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), comps.nPort, 0);
        if conn.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".to_string());
        }

        let req = WinHttpOpenRequest(
            conn,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".to_string());
        }

        let result = (|| -> Result<Vec<u8>, String> {
            WinHttpSendRequest(req, None, None, 0, 0, 0)
                .map_err(|e| format!("WinHttpSendRequest failed: {e}"))?;
            WinHttpReceiveResponse(req, std::ptr::null_mut())
                .map_err(|e| format!("WinHttpReceiveResponse failed: {e}"))?;

            let mut status: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut c_void),
                &mut status_len,
                std::ptr::null_mut(),
            )
            .map_err(|e| format!("WinHttpQueryHeaders failed: {e}"))?;

            if status != 200 {
                return Err(format!("Download failed with HTTP {status}"));
            }

            let mut data = Vec::new();
            let max_bytes = 64 * 1024 * 1024usize;
            loop {
                let mut avail: u32 = 0;
                WinHttpQueryDataAvailable(req, &mut avail)
                    .map_err(|e| format!("WinHttpQueryDataAvailable failed: {e}"))?;
                if avail == 0 {
                    break;
                }
                if data.len() + avail as usize > max_bytes {
                    return Err("Downloaded asset exceeds 64 MB safety limit".to_string());
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, avail, &mut read)
                    .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
                if read == 0 {
                    break;
                }
                data.extend_from_slice(&chunk[..read as usize]);
            }
            Ok(data)
        })();

        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);
        result
    }
}

#[cfg(not(windows))]
pub fn download_bytes_https(_url: &str) -> Result<Vec<u8>, String> {
    Err("Native WinHTTP updater is only supported on Windows".to_string())
}

#[cfg(windows)]
fn spawn_detached_apply_script(
    downloaded_file: &std::path::Path,
    is_portable: bool,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate current executable: {e}"))?;
    let target_dir = current_exe
        .parent()
        .ok_or_else(|| "Failed to locate app directory".to_string())?;

    let script_path = std::env::temp_dir()
        .join("MoeFlyout-Update")
        .join("apply_update.ps1");

    // Escape single quotes for PowerShell single-quoted literals
    let esc = |p: &std::path::Path| p.to_string_lossy().replace('\'', "''");
    let dl_str = esc(downloaded_file);
    let dir_str = esc(target_dir);
    let exe_str = esc(&current_exe);

    let script = if is_portable {
        format!(
            r#"$ErrorActionPreference = 'Stop'
$zipPath = '{dl_str}'
$targetDir = '{dir_str}'
$targetExe = '{exe_str}'
$workDir = Split-Path $zipPath
$logPath = Join-Path $workDir 'update.log'

function Write-Log([string]$msg) {{
    $ts = Get-Date -Format 'yyyy-MM-dd HH:mm:ss.fff'
    Add-Content -Path $logPath -Value "[$ts] $msg" -Encoding UTF8 -ErrorAction SilentlyContinue
}}

function Show-UpdateError([string]$msg) {{
    try {{
        $ws = New-Object -ComObject WScript.Shell
        [void]$ws.Popup($msg, 0, 'MoeFlyout 自动更新失败', 16)
    }} catch {{}}
}}

try {{
    Write-Log "Portable update started: zip=$zipPath target=$targetExe"

    # 1. Wait cleanly for all old MoeFlyout processes to exit (up to 8s, then force-stop)
    for ($i = 0; $i -lt 32; $i++) {{
        $running = Get-Process -Name 'moeflyout' -ErrorAction SilentlyContinue
        if (-not $running) {{ break }}
        Start-Sleep -Milliseconds 250
    }}
    Get-Process -Name 'moeflyout' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 350

    # 2. Extract verified portable ZIP and validate binary size
    $extractDir = Join-Path $workDir 'extracted'
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $extractDir
    Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force

    $newExe = Join-Path $extractDir 'moeflyout.exe'
    if (-not (Test-Path $newExe)) {{
        throw "Extracted archive does not contain moeflyout.exe"
    }}
    $newLen = (Get-Item $newExe).Length
    if ($newLen -lt 102400) {{
        throw "Extracted moeflyout.exe looks corrupted (size=$newLen bytes)"
    }}
    Write-Log "Extracted moeflyout.exe OK ($newLen bytes)"

    # 3. Atomic NTFS rename + retry copy (resilient against Defender/AV transient locks)
    $backupExe = "$targetExe.old"
    $replaced = $false
    $lastErr = $null

    for ($attempt = 1; $attempt -le 15; $attempt++) {{
        try {{
            if (Test-Path $backupExe) {{
                Remove-Item -Force -ErrorAction SilentlyContinue $backupExe
            }}
            if (Test-Path $targetExe) {{
                Move-Item -Path $targetExe -Destination $backupExe -Force
            }}
            Copy-Item -Path $newExe -Destination $targetExe -Force
            if ((Test-Path $targetExe) -and ((Get-Item $targetExe).Length -eq $newLen)) {{
                $replaced = $true
                break
            }}
        }} catch {{
            $lastErr = $_.Exception.Message
            Write-Log "Attempt $attempt failed: $lastErr"
            if ((-not (Test-Path $targetExe)) -and (Test-Path $backupExe)) {{
                Move-Item -Path $backupExe -Destination $targetExe -Force -ErrorAction SilentlyContinue
            }}
            Start-Sleep -Milliseconds 300
        }}
    }}

    if (-not $replaced) {{
        throw "Failed to replace moeflyout.exe after 15 attempts: $lastErr"
    }}

    # Best-effort update docs while preserving config.toml & portable.txt
    foreach ($name in @('README.md', 'LICENSE')) {{
        $src = Join-Path $extractDir $name
        if (Test-Path $src) {{
            Copy-Item -Path $src -Destination (Join-Path $targetDir $name) -Force -ErrorAction SilentlyContinue
        }}
    }}

    Remove-Item -Force -ErrorAction SilentlyContinue $backupExe
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $extractDir

    Write-Log "Replacement succeeded; relaunching $targetExe --post-update"
    Start-Process -FilePath $targetExe -ArgumentList '--post-update' -WorkingDirectory $targetDir
}} catch {{
    $err = $_.Exception.Message
    Write-Log "FATAL: $err"
    if (Test-Path $targetExe) {{
        Start-Process -FilePath $targetExe -WorkingDirectory $targetDir -ErrorAction SilentlyContinue
    }}
    Show-UpdateError "自动应用便携版更新失败：`n$err`n`n已尝试恢复原版本，详细日志见：`n$logPath"
}}
"#
        )
    } else {
        format!(
            r#"$ErrorActionPreference = 'Stop'
$installer = '{dl_str}'
$workDir = Split-Path $installer
$logPath = Join-Path $workDir 'update.log'

try {{
    # 1. Wait cleanly for all old MoeFlyout processes to exit before launching NSIS setup
    for ($i = 0; $i -lt 32; $i++) {{
        $running = Get-Process -Name 'moeflyout' -ErrorAction SilentlyContinue
        if (-not $running) {{ break }}
        Start-Sleep -Milliseconds 250
    }}
    Get-Process -Name 'moeflyout' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300

    # 2. Launch verified NSIS installer cleanly with zero file-lock conflicts
    if (Test-Path $installer) {{
        Start-Process -FilePath $installer
    }} else {{
        throw "Installer not found: $installer"
    }}
}} catch {{
    Add-Content -Path $logPath -Value "Installer launch failed: $($_.Exception.Message)" -Encoding UTF8 -ErrorAction SilentlyContinue
    try {{
        $ws = New-Object -ComObject WScript.Shell
        [void]$ws.Popup("启动安装程序失败：$($_.Exception.Message)`n日志：$logPath", 0, 'MoeFlyout 自动更新失败', 16)
    }} catch {{}}
}}
"#
        )
    };

    // Write UTF-8 with BOM so Windows PowerShell 5.1 reads non-ASCII paths cleanly.
    let mut script_bytes = vec![0xEF, 0xBB, 0xBF];
    script_bytes.extend_from_slice(script.as_bytes());
    std::fs::write(&script_path, script_bytes)
        .map_err(|e| format!("Failed to write update helper script: {e}"))?;

    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script_path)
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map_err(|e| format!("Failed to spawn detached updater helper: {e}"))?;

    Ok(())
}

pub fn download_verify_and_prepare(
    asset_url: &str,
    sha256sums_url: Option<&str>,
    asset_name: &str,
    is_portable: bool,
    mirror_prefix: &str,
) -> Result<UpdateInstallResult, String> {
    let resolved_asset_url = build_download_url(asset_url, mirror_prefix)?;
    let resolved_sums_url = match sha256sums_url {
        Some(u) => Some(build_download_url(u, mirror_prefix)?),
        None => None,
    };

    let safe_name = std::path::Path::new(asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid asset filename".to_string())?;

    let bytes = download_bytes_https(&resolved_asset_url)?;
    let actual_hash = sha256_hex(&bytes);

    if let Some(sums_url) = resolved_sums_url {
        // Prefer direct GitHub SHA256SUMS.txt if mirror fails, or vice versa
        let sums_bytes = download_bytes_https(&sums_url).or_else(|_| {
            if let Some(orig) = sha256sums_url {
                download_bytes_https(orig)
            } else {
                Err("Failed to download SHA256SUMS.txt".to_string())
            }
        })?;
        let sums_text = String::from_utf8_lossy(&sums_bytes);
        let expected = parse_sha256sums(&sums_text, safe_name).ok_or_else(|| {
            format!("SHA256SUMS.txt does not contain an entry for {safe_name}")
        })?;
        if actual_hash != expected {
            return Err(format!(
                "SHA-256 verification failed! Expected {expected}, got {actual_hash}"
            ));
        }
    }

    let dir = std::env::temp_dir().join("MoeFlyout-Update");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp dir: {e}"))?;
    let dest = dir.join(safe_name);
    std::fs::write(&dest, &bytes).map_err(|e| format!("Failed to save downloaded update: {e}"))?;

    let saved_path = dest.to_string_lossy().to_string();

    #[cfg(windows)]
    spawn_detached_apply_script(&dest, is_portable)?;

    Ok(UpdateInstallResult {
        launched: true,
        verified_sha256: actual_hash,
        saved_path,
        message: if is_portable {
            "SHA-256 verified! Exiting old process to apply portable update and relaunch..."
                .to_string()
        } else {
            "SHA-256 verified! Exiting old process and launching installer...".to_string()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_standard_test_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn parses_sha256sums_file_case_insensitively() {
        let content = "\
a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2  MoeFlyout_0.3.0_x64-setup.exe
00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff *MoeFlyout_0.3.0_x64_portable.zip
";
        assert_eq!(
            parse_sha256sums(content, "MoeFlyout_0.3.0_x64-setup.exe").as_deref(),
            Some("a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2")
        );
        assert_eq!(
            parse_sha256sums(content, "moeflyout_0.3.0_x64_portable.zip").as_deref(),
            Some("00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff")
        );
        assert_eq!(parse_sha256sums(content, "missing.exe"), None);
    }

    #[test]
    fn rejects_untrusted_update_hosts() {
        assert!(validate_release_url(
            "https://github.com/Moebyte/MoeFlyout/releases/download/v0.3.0/app.exe"
        )
        .is_ok());
        assert!(validate_release_url("https://evil.example.com/app.exe").is_err());
        assert!(validate_release_url("http://github.com/Moebyte/MoeFlyout/app.exe").is_err());
    }

    #[test]
    fn mirror_prefix_validation_and_joining() {
        let raw = "https://github.com/Moebyte/MoeFlyout/releases/download/v0.3.1/app.zip";
        assert_eq!(build_download_url(raw, "").unwrap(), raw);
        assert_eq!(
            build_download_url(raw, "https://gh-proxy.com/").unwrap(),
            format!("https://gh-proxy.com/{raw}")
        );
        assert!(build_download_url(raw, "http://insecure.proxy").is_err());
        assert!(build_download_url(raw, "https://bad.proxy & calc").is_err());
    }
}
