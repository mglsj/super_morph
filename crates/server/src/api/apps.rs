use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState,
    apps::{self, AppView, AvailablePackage},
    error::ApiResult,
    profiles::{self, ProfileView},
};

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct NewApp {
    pub package_name: String,
    /// Defaults to the name the patch bundle gives the app.
    #[ts(optional)]
    pub name: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct AppRename {
    pub name: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct NewProfile {
    pub name: String,
    /// Copy settings, selection and options from this profile.
    #[ts(optional)]
    pub copy_from: Option<i64>,
}

pub async fn list(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<Vec<AppView>>> {
    Ok(Json(apps::list(&state.db).await?))
}

pub async fn available(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<Vec<AvailablePackage>>> {
    Ok(Json(apps::available(&state).await?))
}

pub async fn get(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<AppView>> {
    Ok(Json(apps::get(&state.db, id).await?))
}

pub async fn create(
    _: AdminSession,
    State(state): State<AppState>,
    Json(body): Json<NewApp>,
) -> ApiResult<Json<AppView>> {
    Ok(Json(
        apps::create(&state, &body.package_name, body.name.as_deref()).await?,
    ))
}

pub async fn rename(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<AppRename>,
) -> ApiResult<Json<AppView>> {
    Ok(Json(apps::rename(&state.db, id, &body.name).await?))
}

pub async fn delete(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    apps::delete(&state, id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn create_profile(
    _: AdminSession,
    State(state): State<AppState>,
    Path(app_id): Path<i64>,
    Json(body): Json<NewProfile>,
) -> ApiResult<Json<ProfileView>> {
    Ok(Json(
        profiles::create(&state.db, app_id, &body.name, body.copy_from).await?,
    ))
}
