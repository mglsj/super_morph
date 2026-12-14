//! Signing keys: status, export and upload.

use axum::{
    Json,
    extract::{Multipart, Path, State, multipart::MultipartError},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use ts_rs::TS;

use super::AdminSession;
use crate::{
    AppState,
    error::{ApiError, ApiResult},
    signing::{self, KeystoreSecret, KeystoreView, Purpose, Upload},
};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct KeystoreStatus {
    /// `None` until the first build creates it.
    pub apk: Option<KeystoreView>,
    /// Signs the F-Droid repo index; `None` until the repo is first read.
    pub fdroid: Option<KeystoreView>,
}

pub async fn status(_: AdminSession, State(state): State<AppState>) -> ApiResult<Json<KeystoreStatus>> {
    Ok(Json(KeystoreStatus {
        apk: signing::get(&state.db, Purpose::Apk).await?,
        fdroid: signing::get(&state.db, Purpose::Fdroid).await?,
    }))
}

/// The keystore file, to keep somewhere safe (marks it backed up).
pub async fn file(_: AdminSession, State(state): State<AppState>, Path(purpose): Path<String>) -> ApiResult<Response> {
    let purpose: Purpose = purpose.parse()?;
    let bytes = signing::export_file(&state, purpose).await?;
    let disposition = format!("attachment; filename=\"supermorph-{purpose}.keystore\"");
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&disposition).map_err(anyhow::Error::from)?,
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    )
        .into_response())
}

/// The alias and passwords that open the exported file.
pub async fn secret(
    _: AdminSession,
    State(state): State<AppState>,
    Path(purpose): Path<String>,
) -> ApiResult<Json<KeystoreSecret>> {
    Ok(Json(signing::secret(&state, purpose.parse()?).await?))
}

/// Replaces the key with an uploaded keystore: form fields `file`,
/// `password`, and optionally `alias` and `key_password`.
pub async fn upload(
    _: AdminSession,
    State(state): State<AppState>,
    Path(purpose): Path<String>,
    mut multipart: Multipart,
) -> ApiResult<Json<KeystoreView>> {
    let purpose: Purpose = purpose.parse()?;
    let bad = |e: MultipartError| ApiError::BadRequest(e.body_text());
    let mut upload = Upload {
        bytes: Vec::new(),
        password: String::new(),
        key_password: None,
        alias: String::new(),
    };
    while let Some(field) = multipart.next_field().await.map_err(bad)? {
        match field.name() {
            Some("file") => upload.bytes = field.bytes().await.map_err(bad)?.to_vec(),
            Some("password") => upload.password = field.text().await.map_err(bad)?,
            Some("key_password") => upload.key_password = Some(field.text().await.map_err(bad)?),
            Some("alias") => upload.alias = field.text().await.map_err(bad)?,
            _ => {}
        }
    }
    Ok(Json(signing::replace(&state, purpose, upload).await?))
}
