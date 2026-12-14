//! Public: the F-Droid repo, the Obtainium feed, and how to add them.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};

use super::AdminSession;
use crate::{
    AppState,
    error::{ApiError, ApiResult},
    repo::{self, RepoIndex, RepoInfo, RepoSettings},
};

/// `/repo/<file>`: an index file or a listed APK.
pub async fn file(State(state): State<AppState>, headers: HeaderMap, Path(name): Path<String>) -> ApiResult<Response> {
    let index = repo_index(&state, &headers).await?;
    if let Some(bytes) = index.file(&name) {
        let ty = if name.ends_with(".jar") {
            "application/java-archive"
        } else {
            "application/json"
        };
        return Ok((
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, HeaderValue::from_static(ty)),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
            ],
            bytes,
        )
            .into_response());
    }
    let artifact = index.apk(&name).cloned().ok_or(ApiError::NotFound)?;
    super::builds::serve_apk(&state, artifact).await
}

/// `/repo/icons*/<name>`: an app icon. F-Droid clients ask `icons/` or a
/// density folder (`icons-640/`); all get the same picture.
pub async fn icon(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((folder, name)): Path<(String, String)>,
) -> ApiResult<Response> {
    if !folder.starts_with("icons") {
        return Err(ApiError::NotFound);
    }
    let index = repo_index(&state, &headers).await?;
    let bytes = index.icon(&name).ok_or(ApiError::NotFound)?;
    let ty = if name.ends_with(".webp") {
        "image/webp"
    } else {
        "image/png"
    };
    // The name carries the icon's hash, so it never changes.
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(ty)),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// The repo's indexes for the address the request came in on.
async fn repo_index(state: &AppState, headers: &HeaderMap) -> ApiResult<Arc<RepoIndex>> {
    repo::index(state, &repo::address(state, headers)).await
}

/// `/obtainium.json`: Obtainium's import file for every app in the repo.
pub async fn obtainium(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let index = repo_index(&state, &headers).await?;
    Ok((
        [(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment; filename=\"supermorph-obtainium.json\""),
        )],
        Json(index.obtainium()),
    )
        .into_response())
}

/// The repo's address, fingerprint and links, for the downloads page.
pub async fn info(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<RepoInfo>> {
    let index = repo_index(&state, &headers).await?;
    Ok(Json(index.info()))
}

pub async fn set_settings(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<RepoSettings>,
) -> ApiResult<Json<RepoSettings>> {
    Ok(Json(repo::set_settings(&state.db, body).await?))
}
