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
    apps::{self, AppUpdate, AppView, AvailablePackage},
    automation,
    error::ApiResult,
    profiles::{self, ProfileView},
    versions::{self, AppVersions},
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

pub async fn update(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<AppUpdate>,
) -> ApiResult<Json<AppView>> {
    Ok(Json(apps::update(&state.db, id, body).await?))
}

pub async fn clear_signer(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<AppView>> {
    Ok(Json(apps::clear_signer(&state.db, id).await?))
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

pub async fn app_versions(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<AppVersions>> {
    Ok(Json(versions::list(&state, id).await?))
}

/// Asks the app's stores for versions now.
pub async fn check_app(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<AppVersions>> {
    automation::check_app(&state, id).await?;
    Ok(Json(versions::list(&state, id).await?))
}

/// `/api/apps/<id>/icon`: the app's icon, taken from its newest build that has
/// one. Admin pages show it in place of the colored initial.
pub async fn icon(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<axum::response::Response> {
    use axum::{
        http::{HeaderValue, StatusCode, header},
        response::IntoResponse,
    };
    let key: Option<String> = sqlx::query_scalar(
        "SELECT b.icon_key FROM build b JOIN profile p ON p.id = b.profile_id
         WHERE p.app_id = ? AND b.icon_key IS NOT NULL ORDER BY b.id DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let key = key.ok_or(crate::error::ApiError::NotFound)?;
    let bytes = state.storage.get_bytes(&key).await?;
    let ty = if key.ends_with(".webp") {
        "image/webp"
    } else {
        "image/png"
    };
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(ty)),
            // A newer build may bring a new icon.
            (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=300")),
        ],
        bytes,
    )
        .into_response())
}
