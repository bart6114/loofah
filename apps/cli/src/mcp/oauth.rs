use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use axum::Router;
use axum::extract::{DefaultBodyLimit, Form, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use chrono::Utc;
use oauth_provider::{Lifetimes, Provider, Storage, bearer, parse_params, token::digest};
use oauth_provider_mcp::{HttpDocuments, mcp_config};
use oauth_provider_sqlite::SqliteStorage;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use uuid::Uuid;

mod page;
#[cfg(test)]
mod tests;

const DB: &str = "oauth.sqlite";
const SCOPE: &str = "loofah:read";
const INVALID_CODE: &str = "This code is invalid, expired or already used.";

#[derive(Clone)]
pub(super) struct OAuth(Arc<Provider<SqliteStorage>>);

async fn database(dir: &Path, create: bool) -> Result<SqlitePool> {
    let opts = SqliteConnectOptions::new()
        .filename(dir.join(DB))
        .create_if_missing(create)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    Ok(SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(opts)
        .await?)
}

impl OAuth {
    pub(super) async fn open(dir: &Path, origin: &str) -> Result<Self> {
        let config = mcp_config(origin, &format!("{origin}/authorize"))
            .with_service_name("Loofah")
            .with_scopes(&[SCOPE])
            .with_lifetimes(Lifetimes {
                refresh: chrono::Duration::days(30),
                code: chrono::Duration::seconds(90),
                ..Lifetimes::default()
            });
        let db = database(dir, true).await?;
        let storage = SqliteStorage::new(db.clone());
        storage.migrate().await?;
        // Each local approval gets its own OAuth subject, including two connections
        // made through the same hosted application.
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS approvals (
                id TEXT PRIMARY KEY, code TEXT UNIQUE, origin TEXT NOT NULL, client TEXT NOT NULL,
                redirect_uri TEXT NOT NULL, params TEXT, expires INTEGER NOT NULL
            )",
        )
        .execute(&db)
        .await?;
        let provider =
            Arc::new(Provider::new(config, storage)?.with_documents(HttpDocuments::new()?));
        let weak = Arc::downgrade(&provider);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(3600));
            loop {
                tick.tick().await;
                let Some(provider) = weak.upgrade() else {
                    break;
                };
                let store = provider.storage();
                let _ = store.sweep(Utc::now() - chrono::Duration::days(1)).await;
                let _ = sqlx::query(
                    "DELETE FROM approvals WHERE expires <= unixepoch()
                     AND NOT EXISTS (SELECT 1 FROM oauth_tokens WHERE subject = approvals.id
                       AND revoked_at IS NULL AND refresh_expires_at > unixepoch() * 1000000)",
                )
                .execute(store.pool())
                .await;
            }
        });
        Ok(Self(provider))
    }

    pub(super) fn routes(&self) -> Router {
        Router::new()
            .route("/authorize", get(authorize))
            .route("/authorize/poll", post(poll))
            .with_state(self.clone())
            .merge(oauth_provider_axum::endpoints(self.0.clone()))
            .layer(DefaultBodyLimit::max(16 * 1024))
    }

    pub(super) async fn authorized(&self, headers: &HeaderMap) -> bool {
        let mut values = headers.get_all(header::AUTHORIZATION).iter();
        let Some(token) = bearer(values.next().and_then(|v| v.to_str().ok())) else {
            return false;
        };
        if values.next().is_some() {
            return false;
        }
        let Ok(Ok(grant)) = self.0.verify(token, &self.0.config().resources[0]).await else {
            return false;
        };
        // Revocation removes the local approval first, so even a concurrent
        // code issuance cannot restore access after the owner disconnected.
        grant.require(&[SCOPE]).is_ok()
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM approvals WHERE id = ? AND origin = ? AND params IS NULL AND code IS NULL)"
            )
            .bind(grant.subject)
            .bind(&self.0.config().issuer)
            .fetch_one(self.0.storage().pool())
            .await
            .unwrap_or(false)
    }
}

fn display_code(ticket: &str) -> String {
    ticket[..8].to_ascii_uppercase()
}

fn display_url(mut url: url::Url) -> String {
    url.set_query(None);
    url.set_fragment(None);
    url.to_string()
}

async fn authorize(
    State(OAuth(provider)): State<OAuth>,
    RawQuery(query): RawQuery,
) -> Result<Response, StatusCode> {
    let params = parse_params(&query.unwrap_or_default()).map_err(|_| StatusCode::BAD_REQUEST)?;
    let req = provider
        .authorization(&params)
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let ticket = Uuid::new_v4().simple().to_string() + &Uuid::new_v4().simple().to_string();
    let code = display_code(&ticket);
    let client = match url::Url::parse(&req.client.client_id) {
        Ok(url) => display_url(url),
        Err(_) => format!(
            "Unverified app: {} ({})",
            req.client.name, req.client.client_id
        ),
    };
    let redirect =
        display_url(url::Url::parse(&req.redirect_uri).map_err(|_| StatusCode::BAD_REQUEST)?);
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(req.params)
        .finish();
    let inserted = sqlx::query(
        "INSERT INTO approvals(id,code,origin,client,redirect_uri,params,expires)
         SELECT ?,?,?,?,?,?,unixepoch()+300
         WHERE (SELECT COUNT(*) FROM approvals WHERE params IS NOT NULL AND expires > unixepoch()) < 128"
    )
    .bind(digest(&ticket))
    .bind(digest(&code))
    .bind(&provider.config().issuer)
    .bind(&client)
    .bind(&redirect)
    .bind(query)
    .execute(provider.storage().pool())
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if inserted.rows_affected() == 0 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    Ok(page::consent(
        &ticket,
        &code,
        &client,
        &redirect,
        StatusCode::OK,
    ))
}

#[derive(Deserialize)]
struct Poll {
    ticket: String,
    cancel: Option<String>,
    check: Option<String>,
}

async fn poll(
    State(OAuth(provider)): State<OAuth>,
    headers: HeaderMap,
    Form(form): Form<Poll>,
) -> Result<Response, StatusCode> {
    let origin = &provider.config().issuer;
    if headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) != Some(origin.as_str()) {
        return Err(StatusCode::FORBIDDEN);
    }
    let id = digest(&form.ticket);
    let db = provider.storage().pool();
    let (waiting, client, redirect, query): (bool, String, String, String) = sqlx::query_as(
        "SELECT code IS NOT NULL, client, redirect_uri, params FROM approvals
         WHERE id = ? AND origin = ? AND expires > unixepoch() AND params IS NOT NULL",
    )
    .bind(&id)
    .bind(origin)
    .fetch_optional(db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::GONE)?;
    if form.check.is_some() {
        return Ok(if waiting {
            StatusCode::ACCEPTED
        } else {
            StatusCode::NO_CONTENT
        }
        .into_response());
    }
    if waiting && form.cancel.is_none() {
        return Ok(page::consent(
            &form.ticket,
            &display_code(&form.ticket),
            &client,
            &redirect,
            StatusCode::ACCEPTED,
        ));
    }
    let params = parse_params(&query).map_err(|_| StatusCode::BAD_REQUEST)?;
    let req = provider
        .authorization(&params)
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let cancel = form.cancel.is_some();
    let claimed = if cancel {
        sqlx::query("DELETE FROM approvals WHERE id = ? AND params IS NOT NULL")
    } else {
        sqlx::query(
            "UPDATE approvals SET params = NULL, expires = unixepoch()+120
             WHERE id = ? AND params IS NOT NULL AND expires > unixepoch() AND code IS NULL",
        )
    }
    .bind(&id)
    .execute(db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if claimed.rows_affected() != 1 {
        return Err(StatusCode::GONE);
    }
    let location = if cancel {
        provider.deny(&req)
    } else {
        provider
            .approve(&req, &id, &[SCOPE.to_owned()])
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    };
    Ok(Redirect::to(&location).into_response())
}

pub(super) async fn inspect(dir: &Path, code: &str) -> Result<Value> {
    let db = database(dir, false).await?;
    let (client, redirect_uri, origin): (String, String, String) = sqlx::query_as(
        "SELECT client, redirect_uri, origin FROM approvals WHERE code = ? AND expires > unixepoch()"
    )
    .bind(digest(&code.trim().to_ascii_uppercase()))
    .fetch_optional(&db)
    .await?
    .context(INVALID_CODE)?;
    Ok(json!({"client":client, "redirect_uri":redirect_uri, "origin":origin}))
}

pub(super) async fn approve(dir: &Path, code: &str) -> Result<()> {
    let db = database(dir, false).await?;
    let changed =
        sqlx::query("UPDATE approvals SET code = NULL WHERE code = ? AND expires > unixepoch()")
            .bind(digest(&code.trim().to_ascii_uppercase()))
            .execute(&db)
            .await?;
    ensure!(changed.rows_affected() == 1, INVALID_CODE);
    Ok(())
}

pub(super) async fn connections(dir: &Path) -> Result<Value> {
    if !dir.join(DB).try_exists()? {
        return Ok(json!([]));
    }
    let db = database(dir, false).await?;
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id, client, redirect_uri FROM approvals
         WHERE code IS NULL AND ((params IS NOT NULL AND expires > unixepoch()) OR EXISTS (
             SELECT 1 FROM oauth_codes WHERE subject = approvals.id AND used_at IS NULL
             AND expires_at > unixepoch() * 1000000
         ) OR EXISTS (
             SELECT 1 FROM oauth_tokens WHERE subject = approvals.id AND revoked_at IS NULL
             AND refresh_expires_at > unixepoch() * 1000000
         )) ORDER BY rowid DESC",
    )
    .fetch_all(&db)
    .await?;
    Ok(Value::Array(rows.into_iter().map(|(id, client, redirect_uri)| {
        json!({"id":id, "client":client, "redirect_uri":redirect_uri})
    }).collect()))
}

pub(super) async fn revoke(dir: &Path, id: &str) -> Result<()> {
    let all = id == "all";
    if all && !dir.join(DB).try_exists()? {
        return Ok(());
    }
    let db = database(dir, false).await?;
    let revoked: Vec<String> = sqlx::query_scalar(
        "DELETE FROM approvals WHERE ? OR (id = ? AND code IS NULL) RETURNING id",
    )
    .bind(all)
    .bind(id)
    .fetch_all(&db)
    .await?;
    ensure!(all || !revoked.is_empty(), "Unknown connection.");
    let store = SqliteStorage::new(db);
    for subject in revoked {
        store.disconnect_all(&subject, Utc::now()).await?;
    }
    Ok(())
}
