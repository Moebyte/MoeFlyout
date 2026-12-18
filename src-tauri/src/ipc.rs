use crate::config::AppConfig;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    pub version: String,
    pub config_path: String,
    pub is_portable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiNavRequest {
    pub tab: String,
    pub check_update: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", content = "payload", rename_all = "snake_case")]
pub enum IpcCommand {
    GetConfig,
    SaveConfig(AppConfig),
    GetRuntimeInfo,
    PreviewVolume,
    PreviewLock { key: String, is_on: bool },
    PreviewMic,
    PreviewBrightness,
    PreviewMedia,
    ConsumeUiNav,
    ShutdownDaemon,
}

#[derive(Debug, Serialize, Deserialize)]
struct IpcRequest {
    token: String,
    command: IpcCommand,
}

#[derive(Debug, Serialize, Deserialize)]
struct IpcResponse {
    ok: bool,
    data: serde_json::Value,
    error: Option<String>,
}

pub fn generate_session_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    format!("{:032x}", nanos ^ (pid.wrapping_mul(0x9E37_79B9_7F4A_7C15)))
}

/// Lightweight stdlib loopback JSON-RPC server on 127.0.0.1:0 (zero Tokio overhead).
pub fn spawn_ipc_server<F>(token: String, handler: F) -> Result<u16, String>
where
    F: Fn(IpcCommand) -> Result<serde_json::Value, String> + Send + Sync + 'static,
{
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("IPC bind failed: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("IPC local_addr failed: {e}"))?
        .port();

    let handler = Arc::new(handler);
    std::thread::Builder::new()
        .name("moeflyout-ipc".to_string())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let tok = token.clone();
                let h = handler.clone();
                let _ = std::thread::spawn(move || handle_client(stream, &tok, &*h));
            }
        })
        .map_err(|e| format!("IPC thread spawn failed: {e}"))?;

    Ok(port)
}

fn handle_client<F>(mut stream: TcpStream, expected_token: &str, handler: &F)
where
    F: Fn(IpcCommand) -> Result<serde_json::Value, String>,
{
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let mut line = String::new();
    {
        let mut reader = BufReader::new(&stream);
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            return;
        }
    }

    let resp = match serde_json::from_str::<IpcRequest>(&line) {
        Ok(req) if req.token == expected_token => match handler(req.command) {
            Ok(data) => IpcResponse {
                ok: true,
                data,
                error: None,
            },
            Err(err) => IpcResponse {
                ok: false,
                data: serde_json::Value::Null,
                error: Some(err),
            },
        },
        Ok(_) => IpcResponse {
            ok: false,
            data: serde_json::Value::Null,
            error: Some("Unauthorized IPC token".to_string()),
        },
        Err(e) => IpcResponse {
            ok: false,
            data: serde_json::Value::Null,
            error: Some(format!("Invalid IPC request: {e}")),
        },
    };

    if let Ok(mut encoded) = serde_json::to_string(&resp) {
        encoded.push('\n');
        let _ = stream.write_all(encoded.as_bytes());
        let _ = stream.flush();
    }
}

/// Client used by the on-demand `--ui` Tauri Settings process.
#[derive(Clone)]
pub struct IpcClient {
    port: u16,
    token: String,
}

impl IpcClient {
    pub fn new(port: u16, token: String) -> Self {
        Self { port, token }
    }

    pub fn call(&self, command: IpcCommand) -> Result<serde_json::Value, String> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port))
            .map_err(|e| format!("IPC connect failed: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));

        let req = IpcRequest {
            token: self.token.clone(),
            command,
        };
        let mut payload =
            serde_json::to_string(&req).map_err(|e| format!("IPC serialize failed: {e}"))?;
        payload.push('\n');
        stream
            .write_all(payload.as_bytes())
            .map_err(|e| format!("IPC write failed: {e}"))?;
        let _ = stream.flush();

        let mut line = String::new();
        let mut reader = BufReader::new(&stream);
        reader
            .read_line(&mut line)
            .map_err(|e| format!("IPC read failed: {e}"))?;

        let resp: IpcResponse =
            serde_json::from_str(&line).map_err(|e| format!("IPC parse failed: {e}"))?;
        if resp.ok {
            Ok(resp.data)
        } else {
            Err(resp.error.unwrap_or_else(|| "Unknown IPC error".to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_server_enforces_token_and_roundtrips_json() {
        let tok = "test_token_1234567890".to_string();
        let port = spawn_ipc_server(tok.clone(), |cmd| match cmd {
            IpcCommand::GetRuntimeInfo => Ok(serde_json::json!({ "version": "0.3.0" })),
            _ => Err("unsupported".to_string()),
        })
        .expect("spawn ipc");

        let ok_client = IpcClient::new(port, tok);
        let res = ok_client
            .call(IpcCommand::GetRuntimeInfo)
            .expect("valid token succeeds");
        assert_eq!(res["version"], "0.3.0");

        let bad_client = IpcClient::new(port, "wrong_token".to_string());
        let err = bad_client
            .call(IpcCommand::GetRuntimeInfo)
            .expect_err("wrong token must fail");
        assert!(err.contains("Unauthorized"));
    }
}
