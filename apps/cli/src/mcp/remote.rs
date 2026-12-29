use std::fs::{self, File};
use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tower_http::{limit::RequestBodyLimitLayer, timeout::TimeoutLayer};

use super::{http, oauth};
use crate::{Error, output};

#[derive(Debug, clap::Args)]
pub struct Options {
    /// Private, machine-local directory for this server's OAuth state
    #[arg(long, env = "LOOF_MCP_STATE_DIR", hide_env_values = true)]
    state_dir: Option<PathBuf>,
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

#[derive(Debug, clap::Subcommand)]
pub enum Command {
    /// Start an OAuth-protected Streamable HTTP server behind an HTTPS proxy
    Serve {
        /// External HTTPS origin without /mcp
        #[arg(long, env = "LOOF_MCP_PUBLIC_URL")]
        public_url: String,
        /// Loopback address and port
        #[arg(long, default_value = "127.0.0.1:8787")]
        listen: SocketAddr,
        /// Private Unix socket instead of TCP (Unix only)
        #[arg(long, conflicts_with = "listen")]
        socket: Option<PathBuf>,
        #[arg(long, hide = true)]
        parent_stdin: bool,
    },
    /// Show a pending authorization request without approving it
    Inspect { code: String },
    /// Approve a code from a connection you started in your browser
    Approve {
        code: String,
        /// Skip the confirmation prompt after reviewing the request with inspect
        #[arg(long)]
        yes: bool,
    },
    /// List authorized clients
    Connections,
    /// Revoke one connection by ID, or use all to revoke every connection
    Revoke { id: String },
}

impl Options {
    fn directory(&self) -> Result<PathBuf> {
        if let Some(dir) = &self.state_dir {
            return Ok(dir.clone());
        }
        Ok(dirs::data_local_dir()
            .context("missing local data directory")?
            .join("loof-remote-mcp"))
    }
}

#[derive(Serialize, Deserialize)]
struct Profile {
    vault: PathBuf,
    origin: String,
    generation: String,
}

fn profile(dir: &Path) -> Result<Option<Profile>> {
    match fs::read(dir.join("profile.json")) {
        Ok(bytes) => {
            let profile: Profile = serde_json::from_slice(&bytes)?;
            uuid::Uuid::parse_str(&profile.generation)?;
            Ok(Some(profile))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn private_directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            fs::metadata(path)?.permissions().mode() & 0o077 == 0,
            "choose a private OAuth state directory with permissions 0700"
        );
    }
    Ok(())
}

fn bind_profile(dir: &Path, vault: &Path, origin: &str) -> Result<(File, PathBuf)> {
    let vault = vault.canonicalize()?;
    private_directory(dir)?;
    ensure!(
        !dir.canonicalize()?.starts_with(&vault),
        "keep OAuth state outside the vault"
    );
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("server.lock"))?;
    lock.try_lock()
        .context("another server is using this OAuth state directory")?;
    if let Some(current) = profile(dir)?
        && current.origin == origin
        && current.vault == vault
    {
        let path = dir.join(current.generation);
        private_directory(&path)?;
        return Ok((lock, path));
    }

    // Never resurrect old credentials, even when switching back to a previous vault.
    let next = Profile {
        vault,
        origin: origin.to_owned(),
        generation: uuid::Uuid::new_v4().to_string(),
    };
    let path = dir.join(&next.generation);
    private_directory(&path)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, &next)?;
    file.as_file().sync_all()?;
    file.persist(dir.join("profile.json"))?;
    Ok((lock, path))
}

fn cli_error(e: anyhow::Error) -> Error {
    Error::operation("remote MCP", format!("{e:#}"))
}

pub(crate) async fn manage(options: &Options, json: bool) -> crate::Result<()> {
    let (name, data) = management(options, json).await.map_err(cli_error)?;
    let text = if json {
        output::json(name, &data, None)?
    } else {
        output::raw_json(&data)?
    };
    output::emit(&text);
    Ok(())
}

async fn management(options: &Options, json: bool) -> Result<(&'static str, serde_json::Value)> {
    let root = options.directory()?;
    let command = options
        .command
        .as_ref()
        .context("missing management command")?;
    let Some(profile) = profile(&root)? else {
        return match command {
            Command::Revoke { id } if id == "all" => {
                Ok(("mcp revoke", serde_json::json!({"revoked": id})))
            }
            Command::Connections => Ok(("mcp connections", serde_json::json!([]))),
            _ => bail!("no remote MCP server configured in this state directory"),
        };
    };
    let dir = root.join(profile.generation);
    match command {
        Command::Inspect { code } | Command::Approve { code, .. } => {
            let mut request = oauth::inspect(&dir, code).await?;
            request["vault"] = serde_json::json!(profile.vault);
            let Command::Approve { yes, .. } = command else {
                return Ok(("mcp inspect", request));
            };
            if !yes {
                ensure!(
                    !json,
                    "review with mcp inspect, then use mcp approve CODE --yes"
                );
                eprintln!("{}", serde_json::to_string_pretty(&request)?);
                eprint!(
                    "Only approve your own connection. Allow access to all notes, summaries, tasks and transcripts? [y/N] "
                );
                io::stderr().flush()?;
                let mut answer = String::new();
                io::stdin().read_line(&mut answer)?;
                ensure!(
                    matches!(answer.trim(), "y" | "Y" | "yes"),
                    "approval cancelled"
                );
            }
            oauth::approve(&dir, code).await?;
            Ok(("mcp approve", serde_json::json!({"approved":true})))
        }
        Command::Connections => Ok(("mcp connections", oauth::connections(&dir).await?)),
        Command::Revoke { id } => {
            oauth::revoke(&dir, id).await?;
            Ok(("mcp revoke", serde_json::json!({"revoked":id})))
        }
        Command::Serve { .. } => unreachable!(),
    }
}

fn public_origin(input: &str) -> Result<String> {
    let url = url::Url::parse(input)?;
    ensure!(
        url.scheme() == "https"
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.host().is_some(),
        "public URL must be an HTTPS origin without a path, credentials or query"
    );
    Ok(url.origin().ascii_serialization())
}

struct Limits {
    window: Instant,
    requests: [u32; 5],
}

impl Limits {
    fn new() -> Self {
        Self {
            window: Instant::now(),
            requests: [0; 5],
        }
    }

    fn allow(&mut self, path: &str) -> bool {
        if self.window.elapsed() >= Duration::from_secs(60) {
            *self = Self::new();
        }
        // The proxy may combine many clients under one IP. Keep public registrations
        // and metadata fetches on a smaller budget than authenticated tool calls.
        let (class, limit) = match path {
            "/mcp" => (0, 600),
            "/authorize" => (1, 30),
            "/authorize/poll" => (2, 600),
            "/oauth/register" => (3, 10),
            _ => (4, 120),
        };
        if self.requests[class] >= limit {
            return false;
        }
        self.requests[class] += 1;
        true
    }
}

fn router(
    vault: PathBuf,
    cache: hypr_search_cache::Cache,
    origin: &str,
    oauth: oauth::OAuth,
) -> Result<Router> {
    let challenge = HeaderValue::from_str(&format!(
        r#"Bearer resource_metadata="{origin}/.well-known/oauth-protected-resource/mcp", scope="loofah:read""#
    ))?;
    let routes = oauth.routes();
    let mcp = http::router(vault, cache, origin).layer(middleware::from_fn(
        move |request: Request, next: Next| {
            let oauth = oauth.clone();
            let challenge = challenge.clone();
            async move {
                if !oauth.authorized(request.headers()).await {
                    return (
                        StatusCode::UNAUTHORIZED,
                        [(header::WWW_AUTHENTICATE, challenge)],
                    )
                        .into_response();
                }
                next.run(request).await
            }
        },
    ));

    let host = HeaderValue::from_str(origin.trim_start_matches("https://"))?;
    let origin = HeaderValue::from_str(origin)?;
    let limits = Arc::new(std::sync::Mutex::new(Limits::new()));
    let capacity = Arc::new(tokio::sync::Semaphore::new(32));
    let guard = middleware::from_fn(move |mut request: Request, next: Next| {
        let limits = limits.clone();
        let capacity = capacity.clone();
        let host = host.clone();
        let origin = origin.clone();
        async move {
            let headers = request.headers();
            // Tailscale Funnel rewrites Host to localhost for a Unix upstream.
            let expected = headers.get(header::HOST) == Some(&host);
            let forwarded = headers.get(header::HOST).is_some_and(|v| v == "localhost")
                && headers.get("x-forwarded-host") == Some(&host)
                && headers
                    .get("x-forwarded-proto")
                    .is_some_and(|v| v == "https");
            if !(expected || forwarded)
                || headers.get_all(header::ORIGIN).iter().any(|v| v != origin)
            {
                return StatusCode::FORBIDDEN.into_response();
            }
            if !limits.lock().unwrap().allow(request.uri().path()) {
                return StatusCode::TOO_MANY_REQUESTS.into_response();
            }
            let Ok(_permit) = capacity.try_acquire() else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            request.headers_mut().insert(header::HOST, host);
            let mut response = next.run(request).await;
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            response
        }
    });
    Ok(routes
        .merge(mcp)
        .layer(RequestBodyLimitLayer::new(128 * 1024))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(90),
        ))
        .layer(guard))
}

async fn shutdown(parent_stdin: bool) {
    if parent_stdin {
        let _ = tokio::io::copy(&mut tokio::io::stdin(), &mut tokio::io::sink()).await;
    } else {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(unix)]
fn unix_socket(path: &Path) -> Result<tokio::net::UnixListener> {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    let parent = path.parent().context("missing socket directory")?;
    ensure!(
        path.is_absolute() && fs::metadata(parent)?.permissions().mode() & 0o077 == 0,
        "use an absolute socket path in a private directory (0700)"
    );
    if let Ok(metadata) = fs::symlink_metadata(path) {
        ensure!(
            metadata.file_type().is_socket(),
            "socket path already exists"
        );
        let probe = std::os::unix::net::UnixStream::connect(path);
        ensure!(
            matches!(probe, Err(e) if e.kind() == io::ErrorKind::ConnectionRefused),
            "socket is already in use"
        );
        fs::remove_file(path)?;
    }
    let listener = tokio::net::UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub(crate) async fn serve_remote(
    options: Options,
    vault: &Path,
    cache: hypr_search_cache::Cache,
) -> crate::Result<()> {
    start(options, vault, cache).await.map_err(cli_error)
}

async fn start(options: Options, vault: &Path, cache: hypr_search_cache::Cache) -> Result<()> {
    let dir = options.directory()?;
    let Some(Command::Serve {
        public_url,
        listen,
        parent_stdin,
        socket,
    }) = options.command
    else {
        bail!("missing serve options");
    };
    #[cfg(not(unix))]
    ensure!(socket.is_none(), "Unix sockets require macOS or Linux");
    let origin = public_origin(&public_url)?;
    ensure!(
        listen.ip().is_loopback() && listen.port() != 0,
        "use a loopback address and nonzero port"
    );
    let vault = vault.canonicalize()?;
    ensure!(cache.vault() == vault, "vault changed during startup");
    let (_lock, profile) = bind_profile(&dir, &vault, &origin)?;
    let auth = oauth::OAuth::open(&profile, &origin).await?;
    let app = router(vault, cache, &origin, auth)?;
    #[cfg(unix)]
    if let Some(path) = socket {
        let listener = unix_socket(&path)?;
        println!("READY");
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown(parent_stdin))
            .await?;
        return Ok(());
    }
    let listener = TcpListener::bind(listen).await?;
    println!("READY");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown(parent_stdin))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn private_proxy_and_browser_origin_checks_run_before_oauth() {
        use axum::body::Body;
        use tower::ServiceExt;
        let dir = tempfile::tempdir().unwrap();
        let origin = "https://loof.example:8443";
        let auth = oauth::OAuth::open(dir.path(), origin).await.unwrap();
        let vault = super::super::tests::seed_vault_with_meeting();
        let cache = hypr_search_cache::Cache::new(dir.path(), vault.path()).unwrap();
        let app = router(vault.path().into(), cache, origin, auth).unwrap();
        let probe = async |host: &str, forwarded: &str, browser: &str| {
            let req = axum::http::Request::post("/mcp")
                .header("Host", host)
                .header("X-Forwarded-Host", forwarded)
                .header("X-Forwarded-Proto", "https")
                .header("Origin", browser)
                .body(Body::empty())
                .unwrap();
            app.clone().oneshot(req).await.unwrap()
        };
        let host = "loof.example:8443";
        for (incoming, forward, browser) in [
            ("wrong.example", host, origin),
            ("localhost", "other.example", origin),
            (host, host, "https://other.example"),
            (host, host, "null"),
        ] {
            assert_eq!(
                probe(incoming, forward, browser).await.status(),
                StatusCode::FORBIDDEN
            );
        }
        let response = probe("localhost", host, origin).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(
            response.headers()[header::WWW_AUTHENTICATE]
                .to_str()
                .unwrap()
                .contains("https://loof.example:8443/.well-known/oauth-protected-resource/mcp")
        );
    }

    #[test]
    fn registration_budget_is_separate_from_tool_calls_and_token_rotation() {
        let mut limits = Limits::new();
        for _ in 0..10 {
            assert!(limits.allow("/oauth/register"));
        }
        assert!(!limits.allow("/oauth/register"));
        assert!(limits.allow("/mcp"));
        assert!(limits.allow("/oauth/token"));
    }

    #[test]
    fn only_accepts_https_origins() {
        for input in [
            "http://example.test",
            "https://x/mcp",
            "https://u@x",
            "https://x?url",
            "https://x#y",
        ] {
            assert!(public_origin(input).is_err());
        }
        assert_eq!(
            public_origin("https://EXAMPLE.test:443/").unwrap(),
            "https://example.test"
        );
    }

    #[test]
    fn credentials_are_bound_to_one_active_vault_and_origin() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("private");
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let bind = |vault, origin| bind_profile(&dir, vault, origin).unwrap();
        let (lock, original) = bind(a.path(), "https://a.test");
        assert!(bind_profile(&dir, b.path(), "https://b.test").is_err());
        drop(lock);
        assert_eq!(original, bind(a.path(), "https://a.test").1);
        assert_ne!(original, bind(b.path(), "https://a.test").1);
        let fresh = bind(a.path(), "https://a.test").1;
        assert_ne!(original, fresh);
        assert_ne!(fresh, bind(a.path(), "https://b.test").1);
        assert!(bind_profile(&a.path().join("nested"), a.path(), "https://a.test").is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn never_overwrites_regular_files_or_live_sockets() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        private_directory(&dir).unwrap();
        let socket = dir.join("x");
        fs::write(&socket, b"preserve").unwrap();
        assert!(unix_socket(&socket).is_err());
        assert_eq!(fs::read(&socket).unwrap(), b"preserve");
        fs::remove_file(&socket).unwrap();
        let listener = unix_socket(&socket).unwrap();
        assert!(unix_socket(&socket).is_err());
        drop(listener);
        unix_socket(&socket).unwrap();
    }
}
