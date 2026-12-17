//! MCP credentials are independent of administrator sessions.
use crate::{
    AppState,
    api::{AdminSession, private},
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::FromRow;

pub const SCOPES: [&str; 5] = [
    "read",
    "diagnostics",
    "builds:write",
    "updates:write",
    "notifications:write",
];
#[derive(FromRow, Serialize)]
struct Credential {
    id: i64,
    name: String,
    scopes: String,
    expires_at: i64,
    last_used: Option<i64>,
    revoked_at: Option<i64>,
}
#[derive(FromRow, Serialize)]
struct Audit {
    actor: String,
    tool: String,
    target: Option<i64>,
    result: String,
    created_at: i64,
}
#[derive(Deserialize)]
pub struct Create {
    name: String,
    days: i64,
    scopes: Vec<String>,
}
#[derive(Deserialize)]
pub struct Enable {
    enabled: bool,
}
fn digest(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}
async fn enabled(s: &AppState) -> ApiResult<bool> {
    Ok(sqlx::query_scalar("SELECT enabled FROM agent_config")
        .fetch_one(&s.db)
        .await?)
}
pub async fn list(_: AdminSession, State(s): State<AppState>) -> ApiResult<Response> {
    let credentials: Vec<Credential> =
        sqlx::query_as("SELECT id,name,scopes,expires_at,last_used,revoked_at FROM agent_credentials ORDER BY id DESC")
            .fetch_all(&s.db)
            .await?;
    let audit: Vec<Audit> = sqlx::query_as("SELECT * FROM agent_audit_log ORDER BY id DESC LIMIT 50")
        .fetch_all(&s.db)
        .await?;
    Ok(private(Json(json!({"enabled":enabled(&s).await?,"credentials":credentials,"audit":audit,"scopes":SCOPES,"endpoint":s.config.base_url.as_ref().map(|u|format!("{}/mcp",u.trim_end_matches('/')))})).into_response()))
}
pub async fn enable(_: AdminSession, State(s): State<AppState>, Json(b): Json<Enable>) -> ApiResult<Json<Value>> {
    sqlx::query("UPDATE agent_config SET enabled=?")
        .bind(b.enabled)
        .execute(&s.db)
        .await?;
    Ok(Json(json!({"enabled":b.enabled})))
}
pub async fn create(_: AdminSession, State(s): State<AppState>, Json(b): Json<Create>) -> ApiResult<Response> {
    if !enabled(&s).await? {
        return Err(ApiError::Forbidden("Enable agent access first"));
    }
    if b.name.trim().is_empty()
        || b.name.len() > 80
        || !(1..=365).contains(&b.days)
        || b.scopes.is_empty()
        || b.scopes.len() > 5
        || b.scopes.iter().any(|x| !SCOPES.contains(&x.as_str()))
    {
        return Err(ApiError::BadRequest(
            "Choose a name, valid scopes and 1 to 365 days".into(),
        ));
    }
    let token = format!("sm_{}", hex::encode(rand::random::<[u8; 32]>()));
    let id =
        sqlx::query("INSERT INTO agent_credentials(name,digest,scopes,expires_at) VALUES(?,?,?,unixepoch()+?*86400)")
            .bind(b.name.trim())
            .bind(digest(&token))
            .bind(b.scopes.join(" "))
            .bind(b.days)
            .execute(&s.db)
            .await?
            .last_insert_rowid();
    Ok(private(Json(json!({"id":id,"token":token})).into_response()))
}
pub async fn revoke(_: AdminSession, State(s): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let r = sqlx::query("UPDATE agent_credentials SET revoked_at=coalesce(revoked_at,unixepoch()) WHERE id=?")
        .bind(id)
        .execute(&s.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(Json(json!({"ok":true})))
}

pub struct Principal {
    pub actor: String,
    pub scopes: String,
}
impl Principal {
    pub fn has(&self, scope: &str) -> bool {
        self.scopes.split_whitespace().any(|s| s == scope)
    }
}

// Remote installations can delegate authorization to an OAuth authorization
// server. Discovery and token validation use only operator-configured URLs.
fn oauth(s: &AppState) -> Option<(String, String, String)> {
    let base = s.config.base_url.as_ref()?.trim_end_matches('/');
    let issuer = std::env::var("MCP_OAUTH_ISSUER").ok()?;
    let endpoint = std::env::var("MCP_OAUTH_INTROSPECTION_URL").ok()?;
    if ![base, &issuer, &endpoint].iter().all(|v| v.starts_with("https://")) {
        return None;
    }
    Some((format!("{base}/mcp"), issuer, endpoint))
}
pub async fn metadata(State(s): State<AppState>) -> Response {
    if let Some((resource, issuer, _)) = oauth(&s)
        && enabled(&s).await.unwrap_or(false)
    {
        Json(json!({"resource":resource,"authorization_servers":[issuer],"scopes_supported":SCOPES,"bearer_methods_supported":["header"]})).into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}
async fn introspect(s: &AppState, token: &str) -> Option<Principal> {
    let (resource, issuer, endpoint) = oauth(s)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .ok()?;
    let body: String = reqwest::Url::parse_with_params("https://localhost", &[("token", token)])
        .ok()?
        .query()?
        .into();
    let res = client
        .post(endpoint)
        .basic_auth(
            std::env::var("MCP_OAUTH_CLIENT_ID").ok()?,
            Some(std::env::var("MCP_OAUTH_CLIENT_SECRET").ok()?),
        )
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let data: Value = serde_json::from_slice(&res.bytes().await.ok()?).ok()?;
    // RFC 7662 makes every member but `active` optional: check what is given.
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    if data["active"] != true
        || data.get("iss").is_some_and(|i| i != &Value::String(issuer))
        || data.get("exp").is_some_and(|e| e.as_i64().is_none_or(|e| e <= now))
    {
        return None;
    }
    if data["aud"] != resource
        && !data["aud"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|v| v == &resource))
    {
        return None;
    }
    // Without `scope` the token grants nothing; `sub` names the actor when
    // `client_id` is absent.
    let actor = data["client_id"].as_str().or_else(|| data["sub"].as_str())?;
    Some(Principal {
        actor: format!("oauth:{actor}"),
        scopes: data["scope"].as_str().unwrap_or_default().to_owned(),
    })
}
/// Guards against DNS rebinding: a rebound name arrives with the attacker's
/// host name, never with `localhost`, an IP literal or the configured address.
fn allowed_host(s: &AppState, host: &str) -> bool {
    let Ok(authority) = host.parse::<axum::http::uri::Authority>() else {
        return false;
    };
    let name = authority.host();
    if name.eq_ignore_ascii_case("localhost")
        || name
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok()
    {
        return true;
    }
    s.config
        .base_url
        .as_deref()
        .and_then(|u| reqwest::Url::parse(u).ok())
        .is_some_and(|u| {
            let configured = match (u.host_str(), u.port()) {
                (Some(h), Some(p)) => format!("{h}:{p}"),
                (Some(h), None) => h.to_owned(),
                _ => return false,
            };
            configured.eq_ignore_ascii_case(host)
        })
}

/// Counts a call against `actor`'s budget of `limit` per minute.
async fn within_rate(s: &AppState, actor: &str, limit: i64) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO agent_rate(actor,window,calls) VALUES(?,unixepoch()/60,1)
         ON CONFLICT(actor) DO UPDATE SET calls=CASE WHEN window=excluded.window THEN calls+1 ELSE 1 END,
           window=excluded.window WHERE window<>excluded.window OR calls<?",
    )
    .bind(actor)
    .bind(limit)
    .execute(&s.db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn authorize(s: &AppState, h: &HeaderMap) -> Result<Principal, Response> {
    let denied = || {
        let challenge = oauth(s)
            .map(|(url, _, _)| {
                format!(
                    "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\", scope=\"read\"",
                    url.trim_end_matches("/mcp")
                )
            })
            .unwrap_or_else(|| "Bearer".into());
        (StatusCode::UNAUTHORIZED, [("www-authenticate", challenge)]).into_response()
    };
    if !enabled(s).await.unwrap_or(false) {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    let host = h.get("host").and_then(|v| v.to_str().ok()).unwrap_or("");
    if !allowed_host(s, host) || h.contains_key("origin") {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    let token = h
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| !v.is_empty() && v.len() < 8192)
        .ok_or_else(denied)?;
    let p = if token.starts_with("sm_") {
        let row:Option<(i64,String,String)>=sqlx::query_as("SELECT id,name,scopes FROM agent_credentials WHERE digest=? AND revoked_at IS NULL AND expires_at>unixepoch()").bind(digest(token)).fetch_optional(&s.db).await.map_err(|_|denied())?;
        let (id, name, scopes) = row.ok_or_else(denied)?;
        Principal {
            actor: format!("#{id} {name}"),
            scopes,
        }
    } else {
        // Anyone can present an unknown token, so bound the calls it costs
        // the authorization server before making one.
        if oauth(s).is_none() {
            return Err(denied());
        }
        if !within_rate(s, "oauth:introspection", 120).await.map_err(|_| denied())? {
            return Err(StatusCode::TOO_MANY_REQUESTS.into_response());
        }
        introspect(s, token).await.ok_or_else(denied)?
    };
    if !within_rate(s, &p.actor, 60).await.map_err(|_| denied())? {
        return Err(StatusCode::TOO_MANY_REQUESTS.into_response());
    }
    if token.starts_with("sm_") {
        let used=sqlx::query("UPDATE agent_credentials SET last_used=unixepoch() WHERE digest=? AND revoked_at IS NULL AND expires_at>unixepoch()").bind(digest(token)).execute(&s.db).await.map_err(|_|denied())?;
        if used.rows_affected() == 0 {
            return Err(denied());
        }
    }
    Ok(p)
}
