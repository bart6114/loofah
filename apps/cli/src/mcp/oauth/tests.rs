use super::*;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use tower::ServiceExt;

const ORIGIN: &str = "https://vault.example";
const CALLBACK: &str = "https://client.example/callback";
const FORM: &str = "application/x-www-form-urlencoded";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

async fn body(response: Response) -> String {
    String::from_utf8(
        to_bytes(response.into_body(), 100_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

async fn register(oauth: &OAuth) -> String {
    let payload = json!({
        "client_name": "<script>Client</script>",
        "redirect_uris": [CALLBACK],
        "token_endpoint_auth_method": "none"
    });
    let response = oauth
        .routes()
        .oneshot(
            Request::post("/oauth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let response: Value = serde_json::from_str(&body(response).await).unwrap();
    response["client_id"].as_str().unwrap().to_string()
}

fn authorize_url(client: &str) -> String {
    format!(
        "/authorize?client_id={client}&redirect_uri={CALLBACK}&response_type=code&resource={ORIGIN}/mcp&scope={SCOPE}&state=abc&code_challenge_method=S256&code_challenge={}",
        oauth_provider::token::pkce_challenge(VERIFIER)
    )
}

async fn start(oauth: &OAuth, client: &str) -> (String, String) {
    let response = oauth
        .routes()
        .oneshot(
            Request::get(authorize_url(client))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = body(response).await;
    assert!(!html.contains("<script>Client"));
    assert!(html.contains("Unverified app"));
    let code = html
        .split_once("<code>")
        .unwrap()
        .1
        .split_once("</code>")
        .unwrap()
        .0;
    let ticket = html
        .split_once("name=\"ticket\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    (code.to_string(), ticket.to_string())
}

async fn check(oauth: &OAuth, ticket: &str, origin: &str) -> Response {
    oauth
        .routes()
        .oneshot(
            Request::post("/authorize/poll")
                .header(header::CONTENT_TYPE, FORM)
                .header(header::ORIGIN, origin)
                .body(Body::from(format!("ticket={ticket}")))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn exchange(oauth: &OAuth, client: &str, params: &str) -> Response {
    oauth
        .routes()
        .oneshot(
            Request::post("/oauth/token")
                .header(header::CONTENT_TYPE, FORM)
                .body(Body::from(format!(
                    "client_id={client}&resource={ORIGIN}/mcp&{params}"
                )))
                .unwrap(),
        )
        .await
        .unwrap()
}

fn headers(token: &Value) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        format!("Bearer {}", token.as_str().unwrap())
            .parse()
            .unwrap(),
    );
    headers
}

async fn connect(oauth: &OAuth, dir: &Path, client: &str) -> Value {
    let (code, ticket) = start(oauth, client).await;
    assert_eq!(inspect(dir, &code).await.unwrap()["redirect_uri"], CALLBACK);
    assert_eq!(
        check(oauth, &ticket, ORIGIN).await.status(),
        StatusCode::ACCEPTED
    );
    assert_eq!(connections(dir).await.unwrap(), json!([]));
    approve(dir, &code.to_ascii_lowercase()).await.unwrap();
    assert!(approve(dir, &code).await.is_err());
    assert_eq!(
        check(oauth, &ticket, "https://other.example")
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(check(oauth, &code, ORIGIN).await.status(), StatusCode::GONE);
    let response = check(oauth, &ticket, ORIGIN).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        check(oauth, &ticket, ORIGIN).await.status(),
        StatusCode::GONE
    );
    let location = url::Url::parse(response.headers()[header::LOCATION].to_str().unwrap()).unwrap();
    let query = parse_params(location.query().unwrap()).unwrap();
    assert_eq!(query["iss"], ORIGIN);
    assert_eq!(query["state"], "abc");
    let params = format!(
        "grant_type=authorization_code&code={}&redirect_uri={CALLBACK}&code_verifier={VERIFIER}",
        query["code"]
    );
    assert_eq!(
        exchange(oauth, client, &format!("{params}x"))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let response = exchange(oauth, client, &params).await;
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_str(&body(response).await).unwrap()
}

#[tokio::test]
async fn generic_client_requires_owner_consent_and_revocation_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    revoke(dir, "all").await.unwrap();
    let oauth = OAuth::open(dir, ORIGIN).await.unwrap();
    let client = register(&oauth).await;
    let tokens = connect(&oauth, dir, &client).await;
    let access = headers(&tokens["access_token"]);
    assert!(oauth.authorized(&access).await);
    assert!(!oauth.authorized(&headers(&tokens["refresh_token"])).await);
    drop(oauth);
    let oauth = OAuth::open(dir, ORIGIN).await.unwrap();
    assert!(oauth.authorized(&access).await);
    let list = connections(dir).await.unwrap();
    assert_eq!(list[0]["redirect_uri"], CALLBACK);
    revoke(dir, list[0]["id"].as_str().unwrap()).await.unwrap();
    assert!(!oauth.authorized(&access).await);
    assert_eq!(connections(dir).await.unwrap(), json!([]));
    let params = format!(
        "grant_type=refresh_token&refresh_token={}",
        tokens["refresh_token"].as_str().unwrap()
    );
    assert_eq!(
        exchange(&oauth, &client, &params).await.status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn refresh_replay_invalidates_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let oauth = OAuth::open(dir.path(), ORIGIN).await.unwrap();
    let client = register(&oauth).await;
    let tokens = connect(&oauth, dir.path(), &client).await;
    let params = format!(
        "grant_type=refresh_token&refresh_token={}",
        tokens["refresh_token"].as_str().unwrap()
    );
    let response = exchange(&oauth, &client, &params).await;
    assert_eq!(response.status(), StatusCode::OK);
    let next: Value = serde_json::from_str(&body(response).await).unwrap();
    let access = headers(&next["access_token"]);
    assert!(oauth.authorized(&access).await);
    assert!(!oauth.authorized(&headers(&tokens["access_token"])).await);
    assert_eq!(
        exchange(&oauth, &client, &params).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert!(!oauth.authorized(&access).await);
    assert_eq!(connections(dir.path()).await.unwrap(), json!([]));
}

#[tokio::test]
async fn refuses_bad_requests_and_invalidates_pending_authorizations() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let oauth = OAuth::open(dir, ORIGIN).await.unwrap();
    let client = register(&oauth).await;
    let url = authorize_url(&client);
    for invalid in [
        url.replace("S256", "plain"),
        url.replace(CALLBACK, "https://other.example/callback"),
        url.replace(ORIGIN, "https://other.example"),
        url.replace(SCOPE, "loofah:write"),
        url.replace(&client, "https://localhost/client.json"),
        format!("{url}&client_id={client}"),
    ] {
        let res = oauth
            .routes()
            .oneshot(Request::get(invalid).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }
    let (code, ticket) = start(&oauth, &client).await;
    sqlx::query("UPDATE approvals SET expires = 0")
        .execute(oauth.0.storage().pool())
        .await
        .unwrap();
    assert!(approve(dir, &code).await.is_err());
    assert_eq!(
        check(&oauth, &ticket, ORIGIN).await.status(),
        StatusCode::GONE
    );
    let (code, ticket) = start(&oauth, &client).await;
    approve(dir, &code).await.unwrap();
    revoke(dir, "all").await.unwrap();
    assert_eq!(
        check(&oauth, &ticket, ORIGIN).await.status(),
        StatusCode::GONE
    );
}

#[tokio::test]
async fn discovery_and_browser_cancellation_never_grant_access() {
    let dir = tempfile::tempdir().unwrap();
    let oauth = OAuth::open(dir.path(), ORIGIN).await.unwrap();
    let fetch = async |uri| {
        let response = oauth
            .routes()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        serde_json::from_str::<Value>(&body(response).await).unwrap()
    };
    let metadata = fetch("/.well-known/oauth-authorization-server").await;
    assert_eq!(metadata["issuer"], ORIGIN);
    assert_eq!(metadata["client_id_metadata_document_supported"], true);
    assert_eq!(
        metadata["authorization_response_iss_parameter_supported"],
        true
    );
    assert_eq!(
        metadata["code_challenge_methods_supported"],
        json!(["S256"])
    );
    assert_eq!(
        metadata["registration_endpoint"],
        format!("{ORIGIN}/oauth/register")
    );
    let resource = fetch("/.well-known/oauth-protected-resource/mcp").await;
    assert_eq!(resource["resource"], format!("{ORIGIN}/mcp"));
    assert_eq!(resource["scopes_supported"], json!([SCOPE]));
    let client = register(&oauth).await;
    let (code, ticket) = start(&oauth, &client).await;
    assert_eq!(
        check(&oauth, &format!("{ticket}&check=1"), ORIGIN)
            .await
            .status(),
        StatusCode::ACCEPTED
    );
    approve(dir.path(), &code).await.unwrap();
    assert_eq!(
        check(&oauth, &format!("{ticket}&check=1"), ORIGIN)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    let response = check(&oauth, &format!("{ticket}&cancel=yes"), ORIGIN).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert!(
        response.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .contains("error=access_denied")
    );
    assert_eq!(connections(dir.path()).await.unwrap(), json!([]));
    assert_eq!(
        check(&oauth, &ticket, ORIGIN).await.status(),
        StatusCode::GONE
    );
}

#[test]
fn approval_labels_hide_state_and_query_values() {
    let url =
        url::Url::parse("https://client.example/callback?state=private&secret=private").unwrap();
    assert_eq!(display_url(url), CALLBACK);
}
