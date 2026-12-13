use std::convert::Infallible;

use axum::{
    Json,
    body::Body,
    extract::{Multipart, Path, Query, State, multipart::MultipartError},
    http::{HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event as SseEvent, KeepAlive, Sse},
    },
};
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio_stream::wrappers::{BroadcastStream, errors::BroadcastStreamRecvError};
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState,
    apk_files::{self, ApkFileView},
    builds::{self, Artifact, BuildFilter, BuildTrigger, BuildView, Download},
    error::{ApiError, ApiResult},
    signing::{self, KeystoreView},
};

pub async fn list_apks(
    _: AdminSession,
    State(state): State<AppState>,
    Path(app_id): Path<i64>,
) -> ApiResult<Json<Vec<ApkFileView>>> {
    crate::apps::load(&state.db, app_id).await?;
    Ok(Json(apk_files::list(&state.db, app_id).await?))
}

/// Streams the upload to a temporary file, then hands it to [`apk_files::add`].
pub async fn upload_apk(
    _: AdminSession,
    State(state): State<AppState>,
    Path(app_id): Path<i64>,
    mut multipart: Multipart,
) -> ApiResult<Json<ApkFileView>> {
    let bad = |e: MultipartError| ApiError::BadRequest(e.body_text());
    while let Some(mut field) = multipart.next_field().await.map_err(bad)? {
        if field.name() != Some("file") {
            continue;
        }
        let name = field.file_name().unwrap_or("app.apk").to_string();
        let ext = apk_files::upload_extension(&name)?;
        let tmp = tempfile::Builder::new()
            .suffix(&format!(".{ext}"))
            .tempfile_in(state.config.tmp_dir())
            .map_err(anyhow::Error::from)?;
        let mut file = tokio::fs::File::create(tmp.path()).await.map_err(anyhow::Error::from)?;
        let mut size = 0u64;
        while let Some(chunk) = field.chunk().await.map_err(bad)? {
            size += chunk.len() as u64;
            if size > apk_files::MAX_BYTES {
                let gb = apk_files::MAX_BYTES / (1024 * 1024 * 1024);
                return Err(ApiError::BadRequest(format!("the file is larger than {gb} GB")));
            }
            file.write_all(&chunk).await.map_err(anyhow::Error::from)?;
        }
        file.flush().await.map_err(anyhow::Error::from)?;
        drop(file);
        return Ok(Json(
            apk_files::add(&state, app_id, tmp.path(), &name, apk_files::ApkOrigin::Upload, None).await?,
        ));
    }
    Err(ApiError::BadRequest("send the file in a form field named file".into()))
}

pub async fn delete_apk(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    apk_files::delete(&state, id).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(export)]
pub struct BuildRequest {
    /// Build this upload instead of the profile's target version.
    #[ts(optional)]
    pub apk_file_id: Option<i64>,
}

pub async fn start(
    _: AdminSession,
    State(state): State<AppState>,
    Path(profile_id): Path<i64>,
    body: Option<Json<BuildRequest>>,
) -> ApiResult<Json<BuildView>> {
    let req = body.map(|b| b.0).unwrap_or_default();
    Ok(Json(
        builds::enqueue(&state, profile_id, BuildTrigger::Manual, req.apk_file_id).await?,
    ))
}

pub async fn list(
    _: AdminSession,
    State(state): State<AppState>,
    Query(filter): Query<BuildFilter>,
) -> ApiResult<Json<Vec<BuildView>>> {
    Ok(Json(builds::list(&state.db, &filter).await?))
}

pub async fn get(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<BuildView>> {
    Ok(Json(builds::get(&state.db, id).await?))
}

pub async fn log(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Vec<String>>> {
    Ok(Json(builds::log(&state, id).await?))
}

pub async fn rebuild(
    _: AdminSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<BuildView>> {
    Ok(Json(builds::rebuild(&state, id).await?))
}

pub async fn cancel(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<BuildView>> {
    Ok(Json(builds::cancel(&state, id).await?))
}

pub async fn delete(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    builds::delete(&state, id).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Build status and log lines as server-sent events. A client that falls
/// behind gets a `lagged` event and should refetch what it shows.
pub async fn events(
    _: AdminSession,
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let stream = BroadcastStream::new(state.builds.subscribe()).map(|item| {
        Ok(match item {
            Ok(event) => SseEvent::default().json_data(&event).unwrap_or_default(),
            Err(BroadcastStreamRecvError::Lagged(_)) => SseEvent::default().data(r#"{"type":"lagged"}"#),
        })
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct KeystoreStatus {
    /// `None` until the first build creates it.
    pub apk: Option<KeystoreView>,
    /// Signs the F-Droid repo index; `None` until the repo is first read.
    pub fdroid: Option<KeystoreView>,
}

pub async fn keystore(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<KeystoreStatus>> {
    Ok(Json(KeystoreStatus {
        apk: signing::get(&state.db, signing::Purpose::Apk).await?,
        fdroid: signing::get(&state.db, signing::Purpose::Fdroid).await?,
    }))
}

/// Public: the latest build of each enabled profile.
pub async fn downloads(State(state): State<AppState>) -> ApiResult<Json<Vec<Download>>> {
    Ok(Json(builds::downloads(&state.db).await?))
}

/// Public: the patched APK of a build the downloads page lists.
pub async fn download_file(
    State(state): State<AppState>,
    Path((id, name)): Path<(i64, String)>,
) -> ApiResult<Response> {
    let artifact = builds::public_artifact(&state.db, id, &name).await?;
    serve_apk(&state, artifact).await
}

/// Admin: the patched APK of any succeeded build.
pub async fn artifact(_: AdminSession, State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Response> {
    let artifact = builds::artifact(&state.db, id).await?;
    serve_apk(&state, artifact).await
}

pub(crate) async fn serve_apk(state: &AppState, Artifact { key, name }: Artifact) -> ApiResult<Response> {
    let (size, stream) = state.storage.get_stream(&key).await?;
    let disposition =
        HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(|e| ApiError::Internal(e.into()))?;
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/vnd.android.package-archive"),
            ),
            (header::CONTENT_LENGTH, HeaderValue::from(size)),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}
