use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState,
    error::ApiResult,
    sources::{self, BundleView, SourceUpdate, SourceView},
};

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct NewSource {
    /// `owner/name` or a GitHub URL.
    pub repo: String,
    #[ts(optional)]
    pub name: Option<String>,
    #[ts(optional)]
    pub prerelease: Option<bool>,
}

pub async fn list(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<Vec<SourceView>>> {
    Ok(Json(sources::list(&state.db).await?))
}

pub async fn get(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<SourceView>> {
    Ok(Json(sources::get(&state.db, id).await?))
}

pub async fn create(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<NewSource>,
) -> ApiResult<Json<SourceView>> {
    Ok(Json(
        sources::create(
            &state.db,
            &body.repo,
            body.name.as_deref(),
            body.prerelease.unwrap_or(false),
        )
        .await?,
    ))
}

pub async fn update(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<SourceUpdate>,
) -> ApiResult<Json<SourceView>> {
    Ok(Json(sources::update(&state.db, id, body).await?))
}

pub async fn delete(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    sources::delete(&state, id).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn refresh(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<SourceView>> {
    Ok(Json(sources::refresh(&state, id).await?))
}

pub async fn apply_update(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<SourceView>> {
    Ok(Json(sources::apply_update(&state, id).await?))
}

pub async fn bundle(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<BundleView>> {
    Ok(Json(sources::bundle_view(&state.db, id).await?))
}
