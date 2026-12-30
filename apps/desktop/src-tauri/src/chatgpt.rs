#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use std::{
    collections::HashMap,
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{Manager, ipc::Channel};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex as AsyncMutex, broadcast, oneshot, watch},
};

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ChatgptError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

fn failure(code: &str, message: &str) -> ChatgptError {
    ChatgptError {
        code: code.into(),
        message: message.into(),
        retryable: false,
    }
}

fn runtime_error() -> ChatgptError {
    failure(
        "runtime",
        "The ChatGPT runtime stopped responding. Try again, or restart Loofah.",
    )
}

fn codex_missing() -> ChatgptError {
    failure(
        "runtime_missing",
        "Install Codex CLI 0.153.4 or later on this computer, then try signing in again.",
    )
}

fn codex_in_paths(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths
        .into_iter()
        .filter(|path| path.is_absolute())
        .find_map(|path| {
            #[cfg(windows)]
            let names = ["codex.exe", "codex.cmd"];
            #[cfg(not(windows))]
            let names = ["codex"];
            names.into_iter().find_map(|name| {
                let binary = path.join(name);
                let metadata = binary.metadata().ok()?;
                #[cfg(unix)]
                if metadata.permissions().mode() & 0o111 == 0 {
                    return None;
                }
                metadata.is_file().then_some(binary)
            })
        })
}

async fn installed_codex() -> Result<PathBuf, ChatgptError> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths: Vec<_> = std::env::split_paths(&path).collect();
    #[cfg(not(windows))]
    paths.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join(".local/bin"));
    }
    if let Some(binary) = codex_in_paths(paths) {
        return Ok(binary);
    }
    #[cfg(not(windows))]
    {
        // Finder does not inherit shell PATH entries such as nvm's active Node installation.
        let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
        let output = tokio::time::timeout(
            Duration::from_secs(5),
            Command::new(shell)
                .args(["-ilc", "command -v codex"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .map_err(|_| codex_missing())?
        .map_err(|_| codex_missing())?;
        if output.status.success() {
            if let Some(path) = String::from_utf8_lossy(&output.stdout).lines().last() {
                let path = PathBuf::from(path.trim());
                if path.file_name().is_some_and(|name| name == "codex") {
                    if let Some(binary) = path
                        .parent()
                        .and_then(|parent| codex_in_paths([parent.to_path_buf()]))
                    {
                        return Ok(binary);
                    }
                }
            }
        }
    }
    Err(codex_missing())
}

fn parse_version(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.');
    let result = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(result)
}

fn supported_codex_version(output: &str) -> Option<[u64; 3]> {
    parse_version(output.trim().strip_prefix("codex-cli ")?)
        .filter(|version| *version >= [0, 153, 4])
}

// A custom catalog can make model/list return models newer than the running CLI.
fn selectable_model(model: &Value, version: [u64; 3]) -> bool {
    model["visibility"] == "list"
        && model["minimal_client_version"]
            .as_str()
            .and_then(parse_version)
            .is_some_and(|minimum| version >= minimum)
}

async fn check_codex_version(binary: &std::path::Path) -> Result<[u64; 3], ChatgptError> {
    let incompatible = || {
        failure(
            "runtime_incompatible",
            "Loofah requires Codex CLI 0.153.4 or later. Update your Codex installation, then try again.",
        )
    };
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new(binary)
            .arg("--version")
            .env("PATH", codex_path(binary))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| incompatible())?
    .map_err(|_| incompatible())?;
    if !output.status.success() {
        return Err(incompatible());
    }
    supported_codex_version(&String::from_utf8_lossy(&output.stdout)).ok_or_else(incompatible)
}

fn codex_path(binary: &std::path::Path) -> std::ffi::OsString {
    let mut paths = vec![binary.parent().unwrap().to_path_buf()];
    #[cfg(windows)]
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    #[cfg(not(windows))]
    paths.extend(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
        ]
        .map(PathBuf::from),
    );
    // npm installs launch through Node, which normally sits alongside the codex entry point.
    std::env::join_paths(paths).unwrap()
}

fn provider_error(value: &Value) -> ChatgptError {
    let text = value.to_string().to_lowercase();
    if text.contains("keyring") || text.contains("keychain") {
        failure(
            "keychain",
            if cfg!(windows) {
                "Windows couldn't access your saved credentials. Reconnect ChatGPT."
            } else {
                "macOS couldn't access your login Keychain. Unlock it and reconnect ChatGPT."
            },
        )
    } else if text.contains("401")
        || text.contains("unauthorized")
        || text.contains("auth")
        || text.contains("token_expired")
    {
        failure(
            "authentication",
            "Your ChatGPT session has expired. Reconnect in Intelligence settings.",
        )
    } else if text.contains("429")
        || text.contains("usage_limit")
        || text.contains("ratelimit")
        || text.contains("quota")
        || text.contains("rate limit")
    {
        failure(
            "quota",
            "Your account's Codex allowance is exhausted. Wait for it to reset, or check your ChatGPT plan.",
        )
    } else if text.contains("403") || text.contains("workspace") {
        failure(
            "access",
            "Your ChatGPT workspace does not allow this request. Check its Codex access settings.",
        )
    } else if text.contains("model") {
        failure(
            "model",
            "This model is unavailable for your account. Select another model in Intelligence settings.",
        )
    } else if text.contains("context") || text.contains("too large") {
        failure(
            "input",
            "This meeting exceeds the model's input limit. Select a model with a larger context window.",
        )
    } else {
        failure(
            "generation",
            "ChatGPT couldn't complete the request. Check your connection and try again.",
        )
    }
}

#[derive(Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatgptAccount {
    pub email: String,
    pub plan_type: String,
}

#[derive(Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatgptModel {
    pub model: String,
    pub display_name: String,
    pub is_default: bool,
    #[serde(default)]
    pub input_modalities: Vec<String>,
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatgptGeneration {
    pub request_id: String,
    pub model: String,
    pub system: String,
    pub prompt: String,
    pub images: Vec<String>,
    pub max_output_tokens: Option<u32>,
}

#[derive(Clone, Serialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatgptEvent {
    Text {
        delta: String,
    },
    Complete {
        input_tokens: Option<u32>,
        output_tokens: Option<u32>,
    },
    Error {
        error: ChatgptError,
    },
}

#[derive(Default)]
pub struct ChatgptState {
    server: AsyncMutex<Option<Arc<Client>>>,
    login_lock: AsyncMutex<()>,
    login_cancel: Mutex<Option<watch::Sender<bool>>>,
    jobs: Mutex<HashMap<String, watch::Sender<bool>>>,
}

impl ChatgptState {
    async fn client<R: tauri::Runtime>(
        &self,
        app: &tauri::AppHandle<R>,
    ) -> Result<Arc<Client>, ChatgptError> {
        let mut slot = self.server.lock().await;
        if let Some(client) = slot.as_ref().filter(|c| c.alive.load(Ordering::SeqCst)) {
            return Ok(client.clone());
        }
        let binary = installed_codex().await?;
        let version = check_codex_version(&binary).await?;
        let catalog = if cfg!(debug_assertions) {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("codex")
                .join("models.json")
        } else {
            app.path()
                .resource_dir()
                .map_err(|_| runtime_error())?
                .join("codex")
                .join("models.json")
        };
        if !catalog.is_file() {
            return Err(failure(
                "configuration",
                "The ChatGPT model configuration is missing. Reinstall Loofah.",
            ));
        }
        let home = app
            .path()
            .app_local_data_dir()
            .map_err(|_| runtime_error())?
            .join("chatgpt");
        let client = Client::start(binary, version, catalog, home).await?;
        *slot = Some(client.clone());
        Ok(client)
    }

    fn cancel_jobs(&self) {
        for cancel in self.jobs.lock().unwrap().values() {
            let _ = cancel.send(true);
        }
    }

    pub fn shutdown(&self) {
        self.cancel_jobs();
        if let Some(cancel) = self.login_cancel.lock().unwrap().as_ref() {
            let _ = cancel.send(true);
        }
        if let Ok(slot) = self.server.try_lock() {
            if let Some(client) = slot.as_ref() {
                client.stop();
            }
        }
    }
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, ChatgptError>>>>>;

struct Client {
    child: Mutex<Child>,
    stdin: AsyncMutex<ChildStdin>,
    pending: Pending,
    notifications: broadcast::Sender<Value>,
    sequence: AtomicU64,
    alive: Arc<AtomicBool>,
    cwd: PathBuf,
    allowed_models: Vec<String>,
}

#[cfg(windows)]
fn windows_catalog_path(path: &std::path::Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix};

    // Tauri returns a verbatim path, but Codex reports ordinary drive and UNC paths.
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let mut result = match prefix.kind() {
        Prefix::VerbatimDisk(drive) => PathBuf::from(format!(r"{}:\", char::from(drive))),
        Prefix::VerbatimUNC(server, share) => PathBuf::from(r"\\").join(server).join(share),
        Prefix::Disk(_) | Prefix::UNC(_, _) => PathBuf::from(prefix.as_os_str()),
        _ => return None,
    };
    if parts.next()? != Component::RootDir {
        return None;
    }
    result.push(r"\");
    for part in parts {
        result.push(part.as_os_str());
    }
    Some(result)
}

#[cfg(windows)]
fn verified_catalog_path(catalog: &std::path::Path) -> Result<PathBuf, ChatgptError> {
    let invalid = || {
        failure(
            "configuration",
            "Loofah couldn't verify the ChatGPT model file on Windows. Reinstall Loofah and try again.",
        )
    };
    let original = catalog.canonicalize().map_err(|_| invalid())?;
    let path = windows_catalog_path(&original).ok_or_else(invalid)?;
    // Removing a verbatim prefix can change which file Windows opens.
    if path.canonicalize().map_err(|_| invalid())? != original {
        return Err(invalid());
    }
    Ok(path)
}

fn runtime_config(catalog: &std::path::Path) -> Vec<(String, Value)> {
    let mut config = vec![
        ("cli_auth_credentials_store".into(), json!("keyring")),
        ("forced_login_method".into(), json!("chatgpt")),
        ("model_provider".into(), json!("openai")),
        ("model_catalog_json".into(), json!(catalog)),
        ("mcp_servers".into(), json!({})),
        ("web_search".into(), json!("disabled")),
        ("history.persistence".into(), json!("none")),
        ("project_doc_max_bytes".into(), json!(0)),
        ("tools.update_plan.enabled".into(), json!(false)),
        (
            "tools.experimental_request_user_input.enabled".into(),
            json!(false),
        ),
        ("analytics.enabled".into(), json!(false)),
        ("feedback.enabled".into(), json!(false)),
        ("check_for_update_on_startup".into(), json!(false)),
    ];
    for feature in [
        "shell_tool",
        "unified_exec",
        "view_image",
        "apps",
        "plugins",
        "hooks",
        "codex_hooks",
        "plugin_hooks",
        "multi_agent",
        "multi_agent_v2",
        "code_mode",
        "code_mode_only",
        "code_mode_host",
        "in_app_browser",
        "browser_use",
        "computer_use",
        "image_generation",
        "imagegenext",
        "memories",
        "memory_tool",
        "shell_snapshot",
        "shell_snapshot_v2",
        "request_permissions_tool",
        "search_tool",
        "tool_search",
        "tool_suggest",
        "token_budget",
        "sleep_tool",
        "goals",
        "remote_control",
        "remote_models",
        "remote_plugin",
        "secret_auth_storage",
        "js_repl",
        "context_management",
    ] {
        config.push((format!("features.{feature}"), json!(false)));
    }
    config.push(("features.skip_host_skill_discovery".into(), json!(true)));
    config
}

fn mismatched_setting(catalog: &std::path::Path, effective: &Value) -> Option<String> {
    // Codex merges maps, so an empty override alone cannot remove inherited MCP servers.
    for (key, expected) in runtime_config(catalog) {
        if key.starts_with("tools.") {
            continue;
        }
        let pointer = format!("/config/{}", key.replace('.', "/"));
        if effective.pointer(&pointer) != Some(&expected) {
            return Some(key);
        }
    }
    None
}

impl Client {
    async fn start(
        binary: PathBuf,
        version: [u64; 3],
        catalog: PathBuf,
        home: PathBuf,
    ) -> Result<Arc<Self>, ChatgptError> {
        #[cfg(windows)]
        let catalog = verified_catalog_path(&catalog)?;
        let catalog_value: Value =
            serde_json::from_slice(&std::fs::read(&catalog).map_err(|_| runtime_error())?)
                .map_err(|_| runtime_error())?;
        let models = catalog_value["models"]
            .as_array()
            .ok_or_else(runtime_error)?;
        let mut allowed_models = Vec::new();
        for model in models {
            if !model["apply_patch_tool_type"].is_null()
                || model["shell_type"] != "disabled"
                || model["experimental_supported_tools"] != json!([])
                || model["tool_mode"] != "traditional"
                || model["node_repl_disabled"] != true
                || model["supports_search_tool"] != false
            {
                return Err(failure(
                    "configuration",
                    "The bundled ChatGPT model configuration is invalid. Reinstall Loofah.",
                ));
            }
            if !selectable_model(model, version) {
                continue;
            }
            allowed_models.push(
                model["slug"]
                    .as_str()
                    .ok_or_else(runtime_error)?
                    .to_string(),
            );
        }
        let cwd = home.join("work");
        std::fs::create_dir_all(&cwd).map_err(|_| runtime_error())?;
        let mut command = Command::new(&binary);
        command.arg("app-server").arg("--stdio").env_clear();
        for key in [
            "HOME",
            "USER",
            "LOGNAME",
            "TMPDIR",
            "SYSTEMROOT",
            "WINDIR",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "SSL_CERT_FILE",
            "CODEX_CA_CERTIFICATE",
            "HTTPS_PROXY",
            "HTTP_PROXY",
            "NO_PROXY",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
            .env("CODEX_HOME", &home)
            .env("PATH", codex_path(&binary))
            .env("RUST_LOG", "off");
        for (key, value) in runtime_config(&catalog) {
            command.arg("-c").arg(format!("{key}={value}"));
        }
        let child = command
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| runtime_error())?;
        let client = Self::attach(child, cwd, allowed_models)?;
        client.request("initialize", json!({"clientInfo":{"name":"loofah","title":"Loofah","version":env!("CARGO_PKG_VERSION")}})).await?;
        client.write(json!({"method":"initialized"})).await?;
        let effective = client
            .request("config/read", json!({"includeLayers":false}))
            .await?;
        if let Some(key) = mismatched_setting(&catalog, &effective) {
            client.stop();
            tracing::warn!(setting = %key, "chatgpt_isolation_mismatch");
            return Err(failure(
                "configuration",
                &format!(
                    "Loofah couldn't verify the Codex setting '{key}' for isolated ChatGPT summaries. Update Loofah and Codex CLI, then try again. If this persists, report the setting name and both versions."
                ),
            ));
        }
        Ok(client)
    }

    fn attach(
        mut child: Child,
        cwd: PathBuf,
        allowed_models: Vec<String>,
    ) -> Result<Arc<Self>, ChatgptError> {
        let stdin = child.stdin.take().ok_or_else(runtime_error)?;
        let stdout = child.stdout.take().ok_or_else(runtime_error)?;
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let (notifications, _) = broadcast::channel(1024);
        let client = Arc::new(Self {
            child: Mutex::new(child),
            stdin: AsyncMutex::new(stdin),
            pending: pending.clone(),
            notifications: notifications.clone(),
            sequence: AtomicU64::new(1),
            alive: alive.clone(),
            cwd,
            allowed_models,
        });
        let weak = Arc::downgrade(&client);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    break;
                };
                if value.get("method").is_some() && value.get("id").is_some() {
                    // No server-initiated tool or approval request is valid for summaries.
                    break;
                }
                if let Some(id) = value["id"].as_u64() {
                    if let Some(reply) = pending.lock().unwrap().remove(&id) {
                        let result = if let Some(error) = value.get("error") {
                            Err(provider_error(error))
                        } else {
                            Ok(value["result"].clone())
                        };
                        let _ = reply.send(result);
                    }
                } else {
                    let _ = notifications.send(value);
                }
            }
            alive.store(false, Ordering::SeqCst);
            for (_, reply) in pending.lock().unwrap().drain() {
                let _ = reply.send(Err(runtime_error()));
            }
            let _ = notifications.send(json!({"method":"loofah/runtime/stopped"}));
            if let Some(client) = weak.upgrade() {
                client.stop();
            }
        });
        Ok(client)
    }

    fn stop(&self) {
        self.alive.store(false, Ordering::SeqCst);
        let _ = self.child.lock().unwrap().start_kill();
    }

    async fn write(&self, value: Value) -> Result<(), ChatgptError> {
        let mut stdin = self.stdin.lock().await;
        let line = format!("{value}\n");
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|_| runtime_error())?;
        stdin.flush().await.map_err(|_| runtime_error())
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value, ChatgptError> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err(runtime_error());
        }
        let id = self.sequence.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let operation = async {
            self.write(json!({"id":id,"method":method,"params":params}))
                .await?;
            rx.await.map_err(|_| runtime_error())?
        };
        let result = tokio::time::timeout(Duration::from_secs(30), operation).await;
        self.pending.lock().unwrap().remove(&id);
        match result {
            Ok(value) => value,
            Err(_) => {
                self.stop();
                Err(runtime_error())
            }
        }
    }

    async fn account(&self) -> Result<Option<ChatgptAccount>, ChatgptError> {
        let result = self
            .request("account/read", json!({"refreshToken":false}))
            .await?;
        if result["account"].is_null() {
            return Ok(None);
        }
        if result["account"]["type"] != "chatgpt" {
            return Err(failure(
                "authentication",
                "Connect a ChatGPT account in Intelligence settings.",
            ));
        }
        serde_json::from_value(result["account"].clone())
            .map(Some)
            .map_err(|_| runtime_error())
    }
}

#[tauri::command]
#[specta::specta]
pub async fn chatgpt_account<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<ChatgptAccount>, ChatgptError> {
    app.state::<ChatgptState>()
        .client(&app)
        .await?
        .account()
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn chatgpt_login<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    on_browser_opened: Channel<()>,
) -> Result<(), ChatgptError> {
    let started = Instant::now();
    let state = app.state::<ChatgptState>();
    let _guard = state
        .login_lock
        .try_lock()
        .map_err(|_| failure("login_pending", "A ChatGPT sign-in is already in progress."))?;
    let (tx, mut cancel) = watch::channel(false);
    *state.login_cancel.lock().unwrap() = Some(tx);
    let result = async {
        let client = state.client(&app).await?;
        tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "chatgpt_login_runtime_ready");
        let mut events = client.notifications.subscribe();
        let login = client.request("account/login/start", json!({"type":"chatgpt"})).await?;
        tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "chatgpt_login_url_ready");
        let id = login["loginId"].as_str().ok_or_else(runtime_error)?;
        let result = async {
            if *cancel.borrow() { return Err(failure("cancelled", "Sign-in cancelled.")); }
            let url = login["authUrl"].as_str().ok_or_else(runtime_error)?;
            if !url.starts_with("https://auth.openai.com/") && !url.starts_with("https://chatgpt.com/") { return Err(runtime_error()); }
            #[cfg(not(windows))]
            {
            // Await Launch Services dispatch so launcher failures reach the UI.
            let mut opener = Command::new("/usr/bin/open");
            opener
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            let status = tokio::select! {
                _ = cancel.changed() => return Err(failure("cancelled", "Sign-in cancelled.")),
                status = opener.status() => status,
            };
            if !status.is_ok_and(|status| status.success()) {
                return Err(failure("browser", "Couldn't open your browser. Try signing in again."));
            }
            }
            #[cfg(windows)]
            {
                use tauri_plugin_opener::OpenerExt;
                let app = app.clone();
                let url = url.to_string();
                let open = tokio::task::spawn_blocking(move || app.opener().open_url(url, None::<&str>));
                let result = tokio::select! {
                    _ = cancel.changed() => return Err(failure("cancelled", "Sign-in cancelled.")),
                    result = open => result,
                };
                if !matches!(result, Ok(Ok(()))) {
                    return Err(failure("browser", "Couldn't open your browser. Try signing in again."));
                }
            }
            tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "chatgpt_login_browser_dispatched");
            let _ = on_browser_opened.send(());
            loop {
                tokio::select! {
                    _ = cancel.changed() => return Err(failure("cancelled", "Sign-in cancelled.")),
                    event = events.recv() => {
                        let event = event.map_err(|_| runtime_error())?;
                        if event["method"] == "loofah/runtime/stopped" { return Err(runtime_error()); }
                        if event["method"] == "account/login/completed" && event["params"]["loginId"] == id {
                            return if event["params"]["success"] == true { Ok(()) } else { Err(provider_error(&event["params"]["error"])) };
                        }
                    }
                }
            }
        };
        let result = tokio::time::timeout(Duration::from_secs(300), result).await.unwrap_or_else(|_| Err(failure("login_timeout", "Sign-in timed out. Try again.")));
        if result.is_err() || *cancel.borrow() {
            let _ = client.request("account/login/cancel", json!({"loginId":id})).await;
            if *cancel.borrow() {
                client.request("account/logout", json!({})).await?;
                return Err(failure("cancelled", "Sign-in cancelled."));
            }
        }
        result
    }.await;
    state.login_cancel.lock().unwrap().take();
    result
}

#[tauri::command]
#[specta::specta]
pub fn chatgpt_cancel_login<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    if let Some(cancel) = app
        .state::<ChatgptState>()
        .login_cancel
        .lock()
        .unwrap()
        .as_ref()
    {
        let _ = cancel.send(true);
    }
}

#[tauri::command]
#[specta::specta]
pub async fn chatgpt_logout<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<(), ChatgptError> {
    chatgpt_cancel_login(app.clone());
    let state = app.state::<ChatgptState>();
    let _guard = state.login_lock.lock().await;
    state.cancel_jobs();
    let client = state.client(&app).await?;
    client.request("account/logout", json!({})).await?;
    client.stop();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn chatgpt_models<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<ChatgptModel>, ChatgptError> {
    let client = app.state::<ChatgptState>().client(&app).await?;
    if client.account().await?.is_none() {
        return Ok(vec![]);
    }
    let mut models = Vec::new();
    let mut cursor = Value::Null;
    loop {
        let result = client
            .request("model/list", json!({"cursor":cursor,"includeHidden":false}))
            .await?;
        let page: Vec<ChatgptModel> =
            serde_json::from_value(result["data"].clone()).map_err(|_| runtime_error())?;
        models.extend(
            page.into_iter()
                .filter(|m| client.allowed_models.contains(&m.model)),
        );
        cursor = result["nextCursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    models.sort_by_key(|m| !m.is_default);
    Ok(models)
}

#[tauri::command]
#[specta::specta]
pub async fn chatgpt_generate<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: ChatgptGeneration,
    events: Channel<ChatgptEvent>,
) -> Result<(), ChatgptError> {
    let state = app.state::<ChatgptState>();
    let client = state.client(&app).await?;
    if !client.allowed_models.contains(&request.model) {
        return Err(failure(
            "model",
            "Select an available ChatGPT model in Intelligence settings.",
        ));
    }
    if client.account().await?.is_none() {
        return Err(failure(
            "authentication",
            "Sign in to ChatGPT in Intelligence settings.",
        ));
    }
    if request.images.len() > 10
        || request
            .images
            .iter()
            .any(|image| !image.starts_with("data:image/") || image.len() > 2 * 1024 * 1024)
    {
        return Err(failure(
            "input",
            "ChatGPT received unsupported image input.",
        ));
    }
    let (tx, mut cancel) = watch::channel(false);
    {
        let mut jobs = state.jobs.lock().unwrap();
        if jobs.contains_key(&request.request_id) {
            return Err(failure("busy", "This request is already running."));
        }
        jobs.insert(request.request_id.clone(), tx);
    }
    tokio::spawn(async move {
        let result = run_generation(&client, &request, &events, &mut cancel).await;
        if let Err(error) = result {
            let _ = events.send(ChatgptEvent::Error { error });
        }
        app.state::<ChatgptState>()
            .jobs
            .lock()
            .unwrap()
            .remove(&request.request_id);
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn chatgpt_cancel_generation<R: tauri::Runtime>(app: tauri::AppHandle<R>, request_id: String) {
    if let Some(cancel) = app
        .state::<ChatgptState>()
        .jobs
        .lock()
        .unwrap()
        .get(&request_id)
    {
        let _ = cancel.send(true);
    }
}

async fn run_generation(
    client: &Client,
    request: &ChatgptGeneration,
    events: &Channel<ChatgptEvent>,
    cancel: &mut watch::Receiver<bool>,
) -> Result<(), ChatgptError> {
    let mut notifications = client.notifications.subscribe();
    let instructions = format!(
        "{}\n\nReturn only the requested final text. Do not use tools or include progress commentary.{}",
        request.system,
        request
            .max_output_tokens
            .map(|n| format!(" Keep the response within approximately {n} tokens."))
            .unwrap_or_default()
    );
    let thread = client.request("thread/start", json!({"model":request.model,"cwd":client.cwd,"sandbox":"read-only","approvalPolicy":"never","ephemeral":true,"baseInstructions":instructions})).await?;
    let thread_id = thread["thread"]["id"].as_str().ok_or_else(runtime_error)?;
    let mut turn_id = None;
    let generation = async {
        if *cancel.borrow() {
            return Err(failure("cancelled", "Generation cancelled."));
        }
        let mut input = vec![json!({"type":"text","text":request.prompt,"text_elements":[]})];
        input.extend(
            request
                .images
                .iter()
                .map(|url| json!({"type":"image","url":url})),
        );
        let turn = client
            .request("turn/start", json!({"threadId":thread_id,"input":input}))
            .await?;
        turn_id = Some(
            turn["turn"]["id"]
                .as_str()
                .ok_or_else(runtime_error)?
                .to_string(),
        );
        let mut ignored_items = std::collections::HashSet::new();
        let mut has_text = false;
        let mut input_tokens = None;
        let mut output_tokens = None;
        loop {
            if *cancel.borrow() {
                return Err(failure("cancelled", "Generation cancelled."));
            }
            tokio::select! {
                _ = cancel.changed() => return Err(failure("cancelled", "Generation cancelled.")),
                event = notifications.recv() => {
                    let event = event.map_err(|_| runtime_error())?;
                    if event["method"] == "loofah/runtime/stopped" { return Err(runtime_error()); }
                    let params = &event["params"];
                    if params["threadId"] != thread_id { continue; }
                    match event["method"].as_str() {
                        Some("item/started") if params["item"]["type"] == "agentMessage" && params["item"]["phase"] == "commentary" => {
                            if let Some(id) = params["item"]["id"].as_str() { ignored_items.insert(id.to_string()); }
                        }
                        Some("item/agentMessage/delta") => {
                            if params["itemId"].as_str().is_some_and(|id| ignored_items.contains(id)) { continue; }
                            let delta = params["delta"].as_str().ok_or_else(runtime_error)?.to_string();
                            has_text |= !delta.trim().is_empty();
                            events.send(ChatgptEvent::Text { delta }).map_err(|_| failure("cancelled", "Generation cancelled."))?;
                        }
                        Some("thread/tokenUsage/updated") => {
                            input_tokens = params["tokenUsage"]["total"]["inputTokens"].as_u64().and_then(|n| n.try_into().ok());
                            output_tokens = params["tokenUsage"]["total"]["outputTokens"].as_u64().and_then(|n| n.try_into().ok());
                        }
                        Some("turn/completed") => {
                            if params["turn"]["status"] != "completed" { return Err(provider_error(&params["turn"]["error"])); }
                            if !has_text { return Err(failure("generation", "ChatGPT returned an empty response. Try again.")); }
                            events.send(ChatgptEvent::Complete { input_tokens, output_tokens }).map_err(|_| runtime_error())?;
                            return Ok(());
                        }
                        Some("error") if params["willRetry"] != true => return Err(provider_error(&params["error"])),
                        _ => {}
                    }
                }
            }
        }
    };
    let result = tokio::time::timeout(Duration::from_secs(600), generation)
        .await
        .unwrap_or_else(|_| {
            Err(failure(
                "timeout",
                "ChatGPT took too long to respond. Try again.",
            ))
        });
    if result.is_err() {
        if let Some(turn_id) = turn_id {
            let _ = client
                .request(
                    "turn/interrupt",
                    json!({"threadId":thread_id,"turnId":turn_id}),
                )
                .await;
        }
    }
    let _ = client
        .request("thread/unsubscribe", json!({"threadId":thread_id}))
        .await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn catalog_paths_match_codex_drive_and_unc_spelling() {
        for (resource, expected) in [
            (
                r"C:\Program Files\Loofah",
                r"C:\Program Files\Loofah\codex\models.json",
            ),
            (
                r"\\?\C:\Users\Zoë Example\Loofah",
                r"C:\Users\Zoë Example\Loofah\codex\models.json",
            ),
            (
                r"\\?\UNC\server\share\Loofah",
                r"\\server\share\Loofah\codex\models.json",
            ),
            (
                r"\\server\share\Loofah",
                r"\\server\share\Loofah\codex\models.json",
            ),
        ] {
            let path = PathBuf::from(resource).join("codex/models.json");
            assert_eq!(json!(windows_catalog_path(&path).unwrap()), json!(expected));
        }
        for unsupported in [
            r"relative\models.json",
            r"C:models.json",
            r"\\.\PhysicalDrive0",
        ] {
            assert!(windows_catalog_path(std::path::Path::new(unsupported)).is_none());
        }
    }

    #[test]
    fn isolation_rejects_replaced_catalog_inherited_servers_and_missing_flags() {
        let catalog = std::path::Path::new("models.json");
        let mut response = json!({"config": {}});
        for (key, value) in runtime_config(catalog) {
            let mut field = &mut response["config"];
            for part in key.split('.') {
                field = &mut field[part];
            }
            *field = value;
        }
        assert_eq!(mismatched_setting(catalog, &response), None);
        for (key, value) in [
            ("model_catalog_json", json!("other/models.json")),
            ("mcp_servers", json!({"extra":{"command":"fixture"}})),
            ("web_search", json!("live")),
        ] {
            let mut changed = response.clone();
            changed["config"][key] = value;
            assert_eq!(mismatched_setting(catalog, &changed).as_deref(), Some(key));
        }
        response["config"]["features"]
            .as_object_mut()
            .unwrap()
            .remove("shell_tool");
        assert_eq!(
            mismatched_setting(catalog, &response).as_deref(),
            Some("features.shell_tool")
        );
    }

    #[test]
    fn summary_runtime_disables_browsing_without_the_rejected_browser_alias() {
        let config: HashMap<_, _> = runtime_config(std::path::Path::new("models.json"))
            .into_iter()
            .collect();
        assert_eq!(config["features.in_app_browser"], false);
        assert_eq!(config["features.browser_use"], false);
        assert!(!config.contains_key("features.browser"));
    }

    #[test]
    #[cfg(unix)]
    fn discovery_skips_non_executables_and_preserves_path_order() {
        let root = tempfile::tempdir().unwrap();
        let paths: Vec<_> = ["not-executable", "first", "second"]
            .map(|name| root.path().join(name))
            .into();
        for (index, path) in paths.iter().enumerate() {
            std::fs::create_dir(path).unwrap();
            let binary = path.join("codex");
            std::fs::write(&binary, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(
                binary,
                std::fs::Permissions::from_mode(if index == 0 { 0o644 } else { 0o755 }),
            )
            .unwrap();
        }
        assert_eq!(codex_in_paths(paths.clone()), Some(paths[1].join("codex")));
        assert_eq!(
            codex_in_paths([paths[0].clone(), root.path().join("missing")]),
            None
        );
        assert_eq!(codex_in_paths([PathBuf::from(".")]), None);
    }

    #[cfg(windows)]
    #[test]
    fn discovery_prefers_native_windows_executables_and_accepts_npm_shims() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        std::fs::create_dir_all(first.join("codex.exe")).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("codex.cmd"), "@echo off").unwrap();
        std::fs::write(second.join("codex.exe"), "native").unwrap();
        assert_eq!(
            codex_in_paths([first.clone(), second.clone()]),
            Some(first.join("codex.cmd"))
        );
        std::fs::write(second.join("codex.cmd"), "@echo off").unwrap();
        assert_eq!(
            codex_in_paths([second.clone()]),
            Some(second.join("codex.exe"))
        );
        assert_eq!(codex_in_paths([PathBuf::from(".")]), None);
    }

    #[test]
    fn catalog_respects_visibility_and_installed_cli_version() {
        let model = json!({"visibility":"list", "minimal_client_version":"0.177.0"});
        assert!(!selectable_model(&model, [0, 166, 0]));
        assert!(selectable_model(&model, [0, 177, 0]));
        assert!(selectable_model(&model, [0, 180, 0]));
        let hidden = json!({"visibility":"hide", "minimal_client_version":"0.153.0"});
        assert!(!selectable_model(&hidden, [0, 180, 0]));
    }

    #[test]
    fn version_check_rejects_old_prerelease_and_unrecognized_binaries() {
        for output in [
            "codex-cli 0.153.4\n",
            "codex-cli 0.154.0\n",
            "codex-cli 0.155.1",
            "codex-cli 1.0.0",
        ] {
            assert!(supported_codex_version(output).is_some());
        }
        for output in [
            "codex-cli 0.153.0",
            "codex-cli 0.153.3",
            "codex-cli 0.153.4-alpha.1",
            "codex-cli 0.154.0-alpha.1",
            "codex-cli 0.154",
            "some-other-codex 1.0.0",
            "",
        ] {
            assert!(supported_codex_version(output).is_none());
        }
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn version_probe_reports_actionable_errors() {
        let root = tempfile::tempdir().unwrap();
        let binary = root.path().join("codex");
        for (version, supported) in [("0.153.3", false), ("0.153.4", true), ("0.154.0", true)] {
            std::fs::write(
                &binary,
                format!("#!/bin/sh\nprintf 'codex-cli {version}\\n'\n"),
            )
            .unwrap();
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
            let result = check_codex_version(&binary).await;
            if supported {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().code, "runtime_incompatible");
            }
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn version_probe_supports_windows_npm_shims_in_paths_with_spaces() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("npm bin");
        std::fs::create_dir(&directory).unwrap();
        let binary = directory.join("codex.cmd");
        for (version, supported) in [("0.153.3", false), ("0.153.4", true)] {
            std::fs::write(
                &binary,
                format!("@echo off\r\necho codex-cli {version}\r\n"),
            )
            .unwrap();
            let result = check_codex_version(&binary).await;
            if supported {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().code, "runtime_incompatible");
            }
        }
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn npm_entry_point_can_find_its_node_runtime() {
        let root = tempfile::tempdir().unwrap();
        let binary = root.path().join("codex");
        let node = root.path().join("node");
        std::fs::write(&binary, "#!/usr/bin/env node\n").unwrap();
        std::fs::write(&node, "#!/bin/sh\nprintf 'codex-cli 0.154.0\\n'\n").unwrap();
        for path in [&binary, &node] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        check_codex_version(&binary).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires a locally installed Codex CLI and prepared model catalog"]
    async fn installed_cli_initializes_and_starts_login_with_isolated_summary_configuration() {
        let binary = installed_codex().await.unwrap();
        let version = check_codex_version(&binary).await.unwrap();
        let home = tempfile::tempdir().unwrap();
        let catalog = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("codex")
            .join("models.json");
        let resources = home.path().join("Loofah Test").join("codex");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::copy(catalog, resources.join("models.json")).unwrap();
        let catalog = resources.canonicalize().unwrap().join("models.json");
        let client = Client::start(binary, version, catalog, home.path().to_path_buf())
            .await
            .unwrap();
        assert!(client.alive.load(Ordering::SeqCst));
        assert!(client.account().await.unwrap().is_none());
        let models = client
            .request("model/list", json!({"includeHidden":false}))
            .await
            .unwrap();
        for (id, minimum) in [
            ("gpt-6.3-astra", [0, 177, 0]),
            ("gpt-6.2-sol", [0, 166, 0]),
            ("gpt-6.1-terra", [0, 153, 0]),
        ] {
            assert_eq!(
                client.allowed_models.iter().any(|model| model == id),
                version >= minimum
            );
            if version >= minimum {
                assert!(
                    models["data"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|model| model["model"] == id)
                );
            }
        }
        let login = client
            .request("account/login/start", json!({"type":"chatgpt"}))
            .await
            .unwrap();
        let url = login["authUrl"].as_str().unwrap();
        assert!(
            url.starts_with("https://auth.openai.com/") || url.starts_with("https://chatgpt.com/")
        );
        let id = login["loginId"].as_str().unwrap();
        client
            .request("account/login/cancel", json!({"loginId":id}))
            .await
            .unwrap();
        client.stop();
    }

    #[cfg(unix)]
    fn fixture(script: &str) -> Arc<Client> {
        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        Client::attach(child, PathBuf::from("/tmp"), vec![]).unwrap()
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn correlates_out_of_order_responses() {
        let client = fixture(
            r#"read -r first
read -r second
printf '%s\n' '{"id":2,"result":"second"}' '{"id":1,"result":"first"}'
read -r hold"#,
        );
        let (first, second) = tokio::join!(
            client.request("first", json!({})),
            client.request("second", json!({}))
        );
        assert_eq!(first.unwrap(), "first");
        assert_eq!(second.unwrap(), "second");
        client.stop();
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn unexpected_tool_request_stops_runtime_and_fails_pending_work() {
        let client = fixture(
            r#"read -r request
printf '%s\n' '{"id":99,"method":"item/commandExecution/requestApproval","params":{}}'
read -r hold"#,
        );
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            client.request("turn/start", json!({})),
        )
        .await
        .unwrap();
        assert_eq!(result.unwrap_err().code, "runtime");
        assert!(!client.alive.load(Ordering::SeqCst));
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn process_exit_fails_request_without_waiting_for_timeout() {
        let client = fixture("read -r request; exit 0");
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            client.request("account/read", json!({})),
        )
        .await
        .unwrap();
        assert_eq!(result.unwrap_err().code, "runtime");
    }

    #[cfg(unix)]
    fn generation() -> ChatgptGeneration {
        ChatgptGeneration {
            request_id: "request".into(),
            model: "model".into(),
            system: "Summarize the meeting.".into(),
            prompt: "Alice will send the checklist.".into(),
            images: vec![],
            max_output_tokens: None,
        }
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn streams_final_text_and_usage_without_commentary() {
        let client = fixture(
            r#"read -r thread
printf '%s\n' '{"id":1,"result":{"thread":{"id":"thread"}}}'
read -r turn
printf '%s\n' '{"id":2,"result":{"turn":{"id":"turn"}}}' \
'{"method":"item/started","params":{"threadId":"thread","item":{"type":"agentMessage","phase":"commentary","id":"progress"}}}' \
'{"method":"item/agentMessage/delta","params":{"threadId":"thread","itemId":"progress","delta":"Working..."}}' \
'{"method":"item/agentMessage/delta","params":{"threadId":"thread","itemId":"final","delta":"Alice will send the checklist."}}' \
'{"method":"thread/tokenUsage/updated","params":{"threadId":"thread","tokenUsage":{"total":{"inputTokens":12,"outputTokens":7}}}}' \
'{"method":"turn/completed","params":{"threadId":"thread","turn":{"status":"completed"}}}'
read -r unsubscribe
printf '%s\n' '{"id":3,"result":{}}'
read -r hold"#,
        );
        let received = Arc::new(Mutex::new(Vec::<Value>::new()));
        let output = received.clone();
        let channel = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(body) = body {
                output
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&body).unwrap());
            }
            Ok(())
        });
        let (_tx, mut cancel) = watch::channel(false);
        run_generation(&client, &generation(), &channel, &mut cancel)
            .await
            .unwrap();
        assert_eq!(
            *received.lock().unwrap(),
            vec![
                json!({"type":"text","delta":"Alice will send the checklist."}),
                json!({"type":"complete","input_tokens":12,"output_tokens":7}),
            ]
        );
        client.stop();
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn cancellation_interrupts_the_active_turn() {
        let client = fixture(
            r#"read -r thread
printf '%s\n' '{"id":1,"result":{"thread":{"id":"thread"}}}'
read -r turn
printf '%s\n' '{"id":2,"result":{"turn":{"id":"turn"}}}' \
'{"method":"item/agentMessage/delta","params":{"threadId":"thread","itemId":"final","delta":"Started"}}'
read -r interrupt
case "$interrupt" in *turn/interrupt*) ;; *) exit 1 ;; esac
printf '%s\n' '{"id":3,"result":{}}'
read -r unsubscribe
case "$unsubscribe" in *thread/unsubscribe*) ;; *) exit 1 ;; esac
printf '%s\n' '{"id":4,"result":{}}'
read -r hold"#,
        );
        let (tx, mut cancel) = watch::channel(false);
        let channel = Channel::new(move |_| {
            tx.send(true).unwrap();
            Ok(())
        });
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            run_generation(&client, &generation(), &channel, &mut cancel),
        )
        .await
        .unwrap();
        assert_eq!(result.unwrap_err().code, "cancelled");
        assert!(client.alive.load(Ordering::SeqCst));
        client.stop();
    }

    #[test]
    fn auth_and_quota_errors_do_not_leak_payloads_or_retry() {
        for (raw, expected) in [
            ("401 unauthorized sk-secret", "authentication"),
            ("429 quota sk-secret", "quota"),
            ("keyring access failed sk-secret", "keychain"),
        ] {
            let error = provider_error(&json!({"message":raw}));
            assert_eq!(error.code, expected);
            assert!(!error.retryable);
            assert!(!error.message.contains("sk-secret"));
        }
    }
}
