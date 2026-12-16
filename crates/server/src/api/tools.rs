//! morphe-desktop: the installed versions, updates and rollbacks.

use axum::{Json, extract::State};
use serde::Deserialize;
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState,
    error::{ApiError, ApiResult},
    morphe::DesktopStatus,
};

pub async fn desktop(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<DesktopStatus>> {
    status(&state).await
}
async fn status(state: &AppState) -> ApiResult<Json<DesktopStatus>> {
    let d = state.desktop.status().await?;
    if let Err(e) = crate::notifications::desktop(state, &d).await {
        tracing::warn!(error=?e,"tool notification failed")
    }
    Ok(Json(d))
}

/// Installs the latest stable morphe-desktop; builds use it from then on.
pub async fn update_desktop(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<DesktopStatus>> {
    state
        .desktop
        .update()
        .await
        .map_err(|e| ApiError::Upstream(format!("{e:#}")))?;
    status(&state).await
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct ActivateTool {
    pub version: String,
}

/// Switches builds to an installed version.
pub async fn activate_desktop(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<ActivateTool>,
) -> ApiResult<Json<DesktopStatus>> {
    if !state
        .desktop
        .activate(&body.version)
        .await
        .map_err(|e| ApiError::BadRequest(format!("{e:#}")))?
    {
        return Err(ApiError::NotFound);
    }
    status(&state).await
}
