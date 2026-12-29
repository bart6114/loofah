use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_settings::SettingsPluginExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;

use crate::embedded_cli;

#[derive(Clone, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteMcpConfig {
    public_url: String,
    listen: String,
}

impl RemoteMcpConfig {
    fn validate(&mut self) -> Result<(), String> {
        let url =
            tauri::Url::parse(&self.public_url).map_err(|_| "Enter a public HTTPS origin.")?;
        if url.scheme() != "https"
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Enter an HTTPS origin without a path, query or credentials.".into());
        }
        self.public_url = url.origin().ascii_serialization();
        if !self
            .listen
            .parse::<SocketAddr>()
            .is_ok_and(|addr| addr.ip().is_loopback() && addr.port() != 0)
        {
            return Err("Enter a loopback address and port, such as 127.0.0.1:8787.".into());
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
struct Enabled {
    vault: PathBuf,
    config: RemoteMcpConfig,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteMcpStatus {
    config: Option<RemoteMcpConfig>,
    running: bool,
    error: Option<String>,
}

#[derive(Deserialize, Serialize, specta::Type)]
pub struct RemoteMcpRequest {
    vault: String,
    client: String,
    redirect_uri: String,
    origin: String,
}

#[derive(Deserialize, Serialize, specta::Type)]
pub struct RemoteMcpConnection {
    id: String,
    client: String,
    redirect_uri: String,
}

#[derive(Default)]
pub struct RemoteMcpState(Mutex<Server>);

#[derive(Default)]
pub(crate) struct Server {
    config: Option<RemoteMcpConfig>,
    child: Option<Child>,
    error: Option<String>,
}

impl RemoteMcpState {
    pub fn shutdown(&self) {
        // The child's parent-stdin watcher also handles a crash or exit during startup.
        if let Ok(mut server) = self.0.try_lock() {
            server.child.take();
        }
    }
}

// The default vault can be the application's data directory. Keep both the
// opt-in and the authorization state in a separate, channel-specific sibling.
fn home<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|dir| dir.join(format!("{}.remote-mcp", app.config().identifier)))
        .ok_or_else(|| "Local application data is unavailable.".to_string())
}

fn active_vault<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let path = app.settings().vault_base().map_err(|e| e.to_string())?;
    if app
        .settings()
        .resolve_startup_vault_base()
        .map_err(|e| e.to_string())?
        != path.as_std_path()
    {
        return Err("Restart Loofah to finish switching vaults.".into());
    }
    let vault = path
        .as_std_path()
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let dir = home(app)?;
    let parent = dir
        .parent()
        .unwrap()
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if parent.starts_with(&vault)
        || dir
            .canonicalize()
            .is_ok_and(|p| p.starts_with(&vault) || vault.starts_with(p))
    {
        return Err("Remote MCP state must be outside your vault.".into());
    }
    Ok(vault)
}

fn cli<R: Runtime>(app: &AppHandle<R>, vault: &Path) -> Result<Command, String> {
    let binary = embedded_cli::resolve_resource_path(app)
        .ok_or("The bundled CLI is missing. Reinstall Loofah to enable remote MCP.")?;
    let mut command = Command::new(binary);
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
        .kill_on_drop(true)
        .arg("--vault-path")
        .arg(vault)
        .args(["mcp", "--state-dir"])
        .arg(home(app)?.join("auth"));
    Ok(command)
}

async fn start(mut command: Command, config: &RemoteMcpConfig) -> Result<Child, String> {
    let mut child = command
        .args([
            "serve",
            "--public-url",
            &config.public_url,
            "--listen",
            &config.listen,
            "--parent-stdin",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start remote MCP: {e}"))?;
    let mut ready = String::new();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    timeout(Duration::from_secs(120), stdout.read_line(&mut ready))
        .await
        .map_err(|_| "Remote MCP startup timed out.")?
        .map_err(|e| e.to_string())?;
    if ready.trim() != "READY" {
        return Err(
            "Remote MCP could not start. Check the listen address and vault access.".into(),
        );
    }
    Ok(child)
}

async fn manage<R: Runtime>(
    app: &AppHandle<R>,
    args: &[&str],
) -> Result<serde_json::Value, String> {
    let vault = app.settings().vault_base().map_err(|e| e.to_string())?;
    let mut command = cli(app, vault.as_std_path())?;
    let output = timeout(
        Duration::from_secs(15),
        command.arg("--json").args(args).output(),
    )
    .await
    .map_err(|_| "Remote MCP command timed out.")?
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let error = serde_json::from_slice::<serde_json::Value>(&output.stderr).unwrap_or_default();
        return Err(error["error"]["message"]
            .as_str()
            .unwrap_or("Remote MCP command failed.")
            .to_string());
    }
    let mut response: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    Ok(response["data"].take())
}

async fn remove_config(dir: &Path) -> Result<(), String> {
    match tokio::fs::remove_file(dir.join("enabled.json")).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not disable remote MCP on startup: {e}")),
    }
}

impl Server {
    fn running(&mut self) -> Result<bool, String> {
        if let Some(child) = &mut self.child {
            if child.try_wait().map_err(|e| e.to_string())?.is_none() {
                return Ok(true);
            }
            self.child = None;
            self.error = Some("Remote MCP stopped unexpectedly.".to_string());
        }
        Ok(false)
    }

    async fn disable<R: Runtime>(&mut self, app: &AppHandle<R>) -> Result<(), String> {
        if let Some(mut child) = self.child.take() {
            child.kill().await.map_err(|e| e.to_string())?;
        }
        let dir = home(app)?;
        remove_config(&dir).await?;
        *self = Self::default();
        if dir.join("auth").exists() {
            manage(app, &["revoke", "all"]).await?;
        }
        Ok(())
    }
}

async fn restore<R: Runtime>(app: &AppHandle<R>, server: &mut Server) -> Result<(), String> {
    let dir = home(app)?;
    let bytes = match tokio::fs::read(dir.join("enabled.json")).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let mut enabled: Enabled = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let vault = active_vault(app)?;
    if enabled.vault != vault {
        return server.disable(app).await;
    }
    enabled.config.validate()?;
    server.config = Some(enabled.config.clone());
    server.child = Some(start(cli(app, &vault)?, &enabled.config).await?);
    Ok(())
}

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<RemoteMcpState>();
        let mut server = state.0.lock().await;
        if server.config.is_none()
            && let Err(error) = restore(&app, &mut server).await
        {
            server.error = Some(error);
        }
    });
}

#[tauri::command]
#[specta::specta]
pub async fn remote_mcp_status<R: Runtime>(app: AppHandle<R>) -> Result<RemoteMcpStatus, String> {
    let state = app.state::<RemoteMcpState>();
    let mut server = state.0.lock().await;
    Ok(RemoteMcpStatus {
        running: server.running()?,
        config: server.config.clone(),
        error: server.error.clone(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn configure_remote_mcp<R: Runtime>(
    app: AppHandle<R>,
    config: Option<RemoteMcpConfig>,
) -> Result<(), String> {
    let state = app.state::<RemoteMcpState>();
    let mut server = state.0.lock().await;
    let Some(mut config) = config else {
        return server.disable(&app).await;
    };
    config.validate()?;
    if server.running()? {
        return Err("Disable remote MCP before changing its settings.".into());
    }
    let vault = active_vault(&app)?;
    // Always clear any residual grants on a fresh opt-in, even after a failed revoke.
    server.disable(&app).await?;
    let child = start(cli(&app, &vault)?, &config).await?;
    let enabled = Enabled {
        vault,
        config: config.clone(),
    };
    let json = serde_json::to_string(&enabled).map_err(|e| e.to_string())?;
    hypr_storage::fs::atomic_write_async(&home(&app)?.join("enabled.json"), &json)
        .await
        .map_err(|e| e.to_string())?;
    server.child = Some(child);
    server.config = Some(config);
    Ok(())
}

pub async fn before_vault_change<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<tokio::sync::MutexGuard<'_, Server>, String> {
    let state = app.state::<RemoteMcpState>().inner();
    let mut server = state.0.lock().await;
    if server.config.is_some() || home(app)?.join("enabled.json").exists() {
        server.disable(app).await?;
    }
    Ok(server)
}

#[tauri::command]
#[specta::specta]
pub async fn switch_vault<R: Runtime>(app: AppHandle<R>, new_path: String) -> Result<(), String> {
    let _guard = before_vault_change(&app).await?;
    app.settings()
        .set_vault_base(new_path.into())
        .await
        .map_err(|e| e.to_string())
}

async fn control<R: Runtime>(
    app: &AppHandle<R>,
    args: &[&str],
) -> Result<serde_json::Value, String> {
    let state = app.state::<RemoteMcpState>();
    let mut server = state.0.lock().await;
    if !server.running()? {
        return Err("Remote MCP is not running.".into());
    }
    manage(app, args).await
}

fn valid_code(code: &str) -> Result<(), String> {
    if code.len() != 8 || !code.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Enter the eight-character code from your browser.".into());
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn inspect_remote_mcp<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> Result<RemoteMcpRequest, String> {
    valid_code(&code)?;
    serde_json::from_value(control(&app, &["inspect", &code]).await?).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn approve_remote_mcp<R: Runtime>(app: AppHandle<R>, code: String) -> Result<(), String> {
    valid_code(&code)?;
    control(&app, &["approve", &code, "--yes"])
        .await
        .map(|_| ())
}

#[tauri::command]
#[specta::specta]
pub async fn remote_mcp_connections<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<RemoteMcpConnection>, String> {
    serde_json::from_value(control(&app, &["connections"]).await?).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn revoke_remote_mcp<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    if id.is_empty() || id.starts_with('-') {
        return Err("Invalid connection.".into());
    }
    control(&app, &["revoke", &id]).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_https_origin_and_loopback_are_allowed() {
        let config = |url: &str, listen: &str| RemoteMcpConfig {
            public_url: url.into(),
            listen: listen.into(),
        };
        let mut good = config("https://MCP.EXAMPLE.COM:443/", "[::1]:8877");
        good.validate().unwrap();
        assert_eq!(good.public_url, "https://mcp.example.com");
        for bad in [
            "http://example.com",
            "https://foo@example.com",
            "https://example.com/mcp",
            "https://example.com?token=123",
            "https://example.com#fragment",
        ] {
            assert!(config(bad, "127.0.0.1:8787").validate().is_err());
        }
        for listen in [
            "0.0.0.0:8787",
            "192.168.1.1:8787",
            "[::]:8787",
            "127.0.0.1:0",
        ] {
            assert!(config(&good.public_url, listen).validate().is_err());
        }
    }

    #[test]
    fn approval_codes_are_single_cli_arguments() {
        assert!(valid_code("a23D45E6").is_ok());
        for bad in ["--help", "abcd", "--abcdef", "abcdef12 --yes", "abcdefge"] {
            assert!(valid_code(bad).is_err());
        }
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn waits_for_readiness_and_detects_a_stopped_server() {
        let config = RemoteMcpConfig {
            public_url: "https://mcp.example.com".into(),
            listen: "127.0.0.1:8787".into(),
        };
        let fixture = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]).kill_on_drop(true);
            command
        };
        assert!(start(fixture("exit 1"), &config).await.is_err());
        let child = start(fixture("echo READY; read -r hold"), &config)
            .await
            .unwrap();
        let mut server = Server {
            child: Some(child),
            config: Some(config),
            ..Default::default()
        };
        assert!(server.running().unwrap());
        server.child.as_mut().unwrap().kill().await.unwrap();
        assert!(!server.running().unwrap());
        assert!(server.error.is_some());
    }

    #[tokio::test]
    async fn disabling_removes_only_the_opt_in() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("enabled.json"), "{}").unwrap();
        std::fs::create_dir(temp.path().join("auth")).unwrap();
        remove_config(temp.path()).await.unwrap();
        remove_config(temp.path()).await.unwrap();
        assert!(!temp.path().join("enabled.json").exists());
        assert!(temp.path().join("auth").exists());
    }
}
