use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::{Client, RequestBuilder, StatusCode, Url, header, redirect};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::timeout;

const ORIGIN: &str = "https://example.test";
const RESOURCE: &str = "https://example.test/mcp";
const CALLBACK: &str = "https://client.test/return";
// RFC 7636 appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn command(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_loof"));
    cmd.kill_on_drop(true)
        .env("HOME", root)
        .env("XDG_DATA_HOME", root)
        .arg("--vault-path")
        .arg(root.join("vault"))
        .args(["mcp", "--state-dir"])
        .arg(root.join("state"));
    cmd
}

async fn manage(root: &Path, args: &[&str]) -> Result<Value> {
    let output = command(root).arg("--json").args(args).output().await?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice::<Value>(&output.stdout)?["data"].take())
}

async fn start(root: &Path) -> Result<(Child, String)> {
    let address = TcpListener::bind("127.0.0.1:0")?.local_addr()?.to_string();
    let mut child = command(root)
        .args([
            "serve",
            "--listen",
            &address,
            "--public-url",
            ORIGIN,
            "--parent-stdin",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = timeout(Duration::from_secs(30), lines.next_line()).await??;
    assert_eq!(ready.as_deref(), Some("READY"));
    Ok((child, format!("http://{address}")))
}

async fn stop(mut child: Child) -> Result<()> {
    drop(child.stdin.take());
    ensure!(
        timeout(Duration::from_secs(10), child.wait())
            .await??
            .success()
    );
    Ok(())
}

async fn response(request: RequestBuilder) -> Result<Value> {
    Ok(request.send().await?.error_for_status()?.json().await?)
}

#[tokio::test]
async fn remote_client_needs_owner_approval_and_loses_access_on_revocation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let session = root.join("vault/sessions/a");
    std::fs::create_dir_all(&session)?;
    std::fs::write(
        session.join("_meta.json"),
        json!({
            "id":"a","title":"Test session","created_at":"2026-01-01T00:00:00Z",
            "started_at":null,"ended_at":null,"tags":[]
        })
        .to_string(),
    )?;
    std::fs::write(session.join("notes.md"), "Shared note")?;
    let (server, base) = start(root).await?;
    let mut headers = header::HeaderMap::new();
    headers.insert(
        header::HOST,
        header::HeaderValue::from_static("example.test"),
    );
    let client = Client::builder()
        .no_proxy()
        .default_headers(headers)
        .timeout(Duration::from_secs(10))
        .redirect(redirect::Policy::none())
        .build()?;
    let mcp = |base: &str| {
        client
            .post(format!("{base}/mcp"))
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"get_meeting","arguments":{"meeting_id":"a"}}}))
    };
    let denied = mcp(&base).send().await?;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert!(
        denied.headers()[header::WWW_AUTHENTICATE]
            .to_str()?
            .contains("resource_metadata")
    );
    let meta =
        response(client.get(format!("{base}/.well-known/oauth-protected-resource/mcp"))).await?;
    assert_eq!(meta["resource"], RESOURCE);
    assert_eq!(meta["authorization_servers"][0], ORIGIN);
    let issuer =
        response(client.get(format!("{base}/.well-known/oauth-authorization-server"))).await?;
    assert_eq!(issuer["issuer"], ORIGIN);
    assert_eq!(issuer["client_id_metadata_document_supported"], true);
    assert_eq!(
        issuer["registration_endpoint"],
        format!("{ORIGIN}/oauth/register")
    );

    let registration = response(client.post(format!("{base}/oauth/register")).json(&json!({
        "client_name":"Example client", "redirect_uris":[CALLBACK],
        "token_endpoint_auth_method":"none", "grant_types":["authorization_code","refresh_token"]
    })))
    .await?;
    let id = registration["client_id"]
        .as_str()
        .context("missing client id")?;
    let page = client
        .get(format!("{base}/authorize"))
        .query(&[
            ("client_id", id),
            ("redirect_uri", CALLBACK),
            ("response_type", "code"),
            ("resource", RESOURCE),
            ("scope", "loofah:read"),
            ("state", "expected"),
            ("code_challenge", CHALLENGE),
            ("code_challenge_method", "S256"),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let field = |key: &str, end: &str| page.split_once(key).unwrap().1.split_once(end).unwrap().0;
    let code = field("<code>", "</code>");
    let ticket = field("name=\"ticket\" value=\"", "\"");
    let poll = || {
        client
            .post(format!("{base}/authorize/poll"))
            .header(header::ORIGIN, ORIGIN)
            .form(&[("ticket", ticket)])
    };
    assert_eq!(poll().send().await?.status(), StatusCode::ACCEPTED);
    assert_eq!(
        manage(root, &["inspect", code]).await?["redirect_uri"],
        CALLBACK
    );
    manage(root, &["approve", code, "--yes"]).await?;
    assert!(manage(root, &["approve", code, "--yes"]).await.is_err());
    let approved = poll().send().await?;
    assert_eq!(approved.status(), StatusCode::SEE_OTHER);
    let redirect = Url::parse(approved.headers()[header::LOCATION].to_str()?)?;
    assert_eq!(&redirect[..url::Position::AfterPath], CALLBACK);
    let params = redirect
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(params["state"], "expected");
    assert_eq!(params["iss"], ORIGIN);
    let exchange = |verifier: &str| {
        client.post(format!("{base}/oauth/token")).form(&[
            ("grant_type", "authorization_code"),
            ("client_id", id),
            ("redirect_uri", CALLBACK),
            ("resource", RESOURCE),
            ("code", params["code"].as_ref()),
            ("code_verifier", verifier),
        ])
    };
    assert_eq!(
        exchange(&"x".repeat(43)).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    let tokens = response(exchange(VERIFIER)).await?;
    stop(server).await?;

    let (server, base) = start(root).await?;
    let refresh = |token: &str| {
        client.post(format!("{base}/oauth/token")).form(&[
            ("grant_type", "refresh_token"),
            ("client_id", id),
            ("resource", RESOURCE),
            ("refresh_token", token),
        ])
    };
    let rotated = response(refresh(tokens["refresh_token"].as_str().unwrap())).await?;
    assert_ne!(rotated["refresh_token"], tokens["refresh_token"]);
    let read = || mcp(&base).bearer_auth(rotated["access_token"].as_str().unwrap());
    for (name, value) in [
        (header::HOST, "other.test"),
        (header::ORIGIN, "https://other.test"),
    ] {
        assert_eq!(
            read().header(name, value).send().await?.status(),
            StatusCode::FORBIDDEN
        );
    }
    let result = response(read()).await?;
    assert_eq!(
        result["result"]["structuredContent"]["note"]["markdown"],
        "Shared note"
    );
    let list = manage(root, &["connections"]).await?;
    manage(root, &["revoke", list[0]["id"].as_str().unwrap()]).await?;
    assert_eq!(read().send().await?.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        refresh(rotated["refresh_token"].as_str().unwrap())
            .send()
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    stop(server).await
}
