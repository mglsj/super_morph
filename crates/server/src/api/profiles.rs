use axum::{
    Json,
    extract::{Multipart, Path, State, multipart::MultipartError},
};
use serde::Deserialize;
use serde_json::{Value, json};
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState,
    error::{ApiError, ApiResult},
    option_files::{self, OptionFileView},
    profiles::{self, ProfileUpdate, ProfileView},
    selection::{self, ProfileSelection, SelectionUpdate},
};

#[derive(Deserialize, Default, TS)]
#[ts(export)]
pub struct SelectionReset {
    /// Only reset this source; all sources when absent.
    #[ts(optional)]
    pub source_id: Option<i64>,
}

pub async fn get(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<ProfileView>> {
    Ok(Json(profiles::get(&state.db, id).await?))
}

pub async fn update(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<ProfileUpdate>,
) -> ApiResult<Json<ProfileView>> {
    Ok(Json(profiles::update(&state.db, id, body).await?))
}

pub async fn delete(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    profiles::delete(&state, id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn selection(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<ProfileSelection>> {
    Ok(Json(selection::get(&state, id).await?))
}

pub async fn save_selection(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<SelectionUpdate>,
) -> ApiResult<Json<ProfileSelection>> {
    Ok(Json(selection::save(&state, id, body).await?))
}

pub async fn reset_selection(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Option<Json<SelectionReset>>,
) -> ApiResult<Json<ProfileSelection>> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    Ok(Json(selection::reset(&state, id, body.source_id).await?))
}

pub async fn upload_option_file(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> ApiResult<Json<OptionFileView>> {
    let bad = |e: MultipartError| ApiError::BadRequest(e.body_text());
    while let Some(field) = multipart.next_field().await.map_err(bad)? {
        if field.name() != Some("file") {
            continue;
        }
        let name = field.file_name().unwrap_or("file").to_string();
        let bytes = field.bytes().await.map_err(bad)?;
        if bytes.len() > option_files::MAX_BYTES {
            let mb = option_files::MAX_BYTES / (1024 * 1024);
            return Err(ApiError::BadRequest(format!("the file is larger than {mb} MB")));
        }
        return Ok(Json(option_files::add(&state, id, &name, &bytes).await?));
    }
    Err(ApiError::BadRequest("send the file in a form field named file".into()))
}

pub async fn delete_option_file(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    option_files::delete(&state, id).await?;
    Ok(Json(json!({ "ok": true })))
}
