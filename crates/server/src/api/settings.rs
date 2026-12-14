//! Settings, the Google Play account and update checks.

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState,
    automation::{self, CheckReport},
    error::{ApiError, ApiResult},
    repo::{self, RepoSettings},
    settings::{self, Automation, BuildSettings},
    stores::{DEFAULT_PLAY_DEVICE, PLAY_DEVICES},
};

/// The Google Play account, without its token.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PlayAccountView {
    pub email: String,
    pub device: String,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PlayDevice {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SettingsView {
    pub automation: Automation,
    pub builds: BuildSettings,
    pub play: Option<PlayAccountView>,
    pub play_devices: Vec<PlayDevice>,
    pub last_check: Option<CheckReport>,
    pub repo: RepoSettings,
}

async fn view(state: &AppState) -> ApiResult<SettingsView> {
    Ok(SettingsView {
        automation: settings::automation(&state.db).await?,
        builds: settings::builds(&state.db, &state.config).await?,
        play: settings::play_account(&state.db, &state.secrets)
            .await?
            .map(|a| PlayAccountView {
                email: a.email,
                device: a.device,
            }),
        play_devices: PLAY_DEVICES
            .iter()
            .map(|(id, label)| PlayDevice {
                id: id.to_string(),
                label: label.to_string(),
            })
            .collect(),
        last_check: automation::last_report(&state.db).await?,
        repo: repo::settings(&state.db).await?,
    })
}

pub async fn get(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<SettingsView>> {
    Ok(Json(view(&state).await?))
}

pub async fn set_automation(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<Automation>,
) -> ApiResult<Json<SettingsView>> {
    settings::set_automation(&state.db, &body).await?;
    state.checks.wake.notify_one();
    Ok(Json(view(&state).await?))
}

pub async fn set_builds(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<BuildSettings>,
) -> ApiResult<Json<SettingsView>> {
    settings::set_builds(&state.db, &body).await?;
    Ok(Json(view(&state).await?))
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct PlaySignIn {
    pub email: String,
    /// The `oauth_token` cookie from Google's embedded sign-in page.
    pub oauth_token: String,
    #[ts(optional)]
    pub device: Option<String>,
}

pub async fn set_play(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<PlaySignIn>,
) -> ApiResult<Json<SettingsView>> {
    let email = body.email.trim();
    let token = body.oauth_token.trim();
    if !email.contains('@') {
        return Err(ApiError::BadRequest("enter the account's email address".into()));
    }
    if !token.starts_with("oauth2_4/") {
        return Err(ApiError::BadRequest(
            "the token is the oauth_token cookie's value; it starts with oauth2_4/".into(),
        ));
    }
    let device = body.device.as_deref().unwrap_or(DEFAULT_PLAY_DEVICE);
    if !PLAY_DEVICES.iter().any(|(id, _)| *id == device) {
        return Err(ApiError::BadRequest("unknown device".into()));
    }
    let account = state
        .services
        .stores
        .play_sign_in(email, token, device)
        .await
        .map_err(|e| ApiError::Upstream(format!("{e:#}")))?;
    settings::set_play_account(&state.db, &state.secrets, Some(&account)).await?;
    Ok(Json(view(&state).await?))
}

pub async fn delete_play(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<SettingsView>> {
    settings::set_play_account(&state.db, &state.secrets, None).await?;
    Ok(Json(view(&state).await?))
}

/// The Google Play account with its token, to sign in elsewhere with it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PlayToken {
    pub email: String,
    /// The lasting AAS token the one-time oauth_token was exchanged for
    /// (apkeep's `--aas-token`, gplaydl and similar take it).
    pub aas_token: String,
    pub device: String,
}

/// A POST, not a GET: the token is never in a cacheable or prefetched
/// response, and the CSRF check applies.
pub async fn export_play(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<PlayToken>> {
    let account = settings::play_account(&state.db, &state.secrets)
        .await?
        .ok_or(ApiError::NotFound)?;
    tracing::info!("the Google Play token was exported");
    Ok(Json(PlayToken {
        email: account.email,
        aas_token: account.aas_token,
        device: account.device,
    }))
}

/// Runs an update check now.
pub async fn check(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<CheckReport>> {
    Ok(Json(automation::check(&state).await?))
}
