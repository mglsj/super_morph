use axum::{Json, extract::State};
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState, auth,
    error::{ApiError, ApiResult},
};

#[derive(Serialize, TS)]
#[ts(export)]
pub struct SetupStatus {
    pub needs_setup: bool,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct Me {
    pub username: String,
}

pub async fn setup_status(State(state): State<AppState>) -> ApiResult<Json<SetupStatus>> {
    Ok(Json(SetupStatus {
        needs_setup: !auth::admin_exists(&state.db).await?,
    }))
}

pub async fn setup(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<Credentials>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    let username =
        auth::validate_credentials(&body.username, &body.password).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let _setup = state.setup_lock.lock().await;
    if !auth::create_admin(&state.db, &username, &body.password).await? {
        return Err(ApiError::Conflict("setup has already been completed"));
    }
    let token = auth::create_session(&state.db).await?;
    Ok((jar.add(session_cookie(&state, token)), Json(Me { username })))
}

pub async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<Credentials>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    let admin = auth::check_login(&state.db, &body.username, &body.password)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let token = auth::create_session(&state.db).await?;
    Ok((
        jar.add(session_cookie(&state, token)),
        Json(Me {
            username: admin.username,
        }),
    ))
}

pub async fn logout(State(state): State<AppState>, jar: CookieJar) -> ApiResult<(CookieJar, Json<serde_json::Value>)> {
    if let Some(c) = jar.get(auth::SESSION_COOKIE) {
        auth::delete_session(&state.db, c.value()).await?;
    }
    let jar = jar.remove(Cookie::build(auth::SESSION_COOKIE).path("/"));
    Ok((jar, Json(serde_json::json!({ "ok": true }))))
}

pub async fn me(AdminSession(admin): AdminSession) -> Json<Me> {
    Json(Me {
        username: admin.username,
    })
}

fn session_cookie(state: &AppState, token: String) -> Cookie<'static> {
    Cookie::build((auth::SESSION_COOKIE, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(state.config.secure_cookies())
        .max_age(time::Duration::seconds(auth::SESSION_TTL_SECS))
        .build()
}
