//! JSON API under `/api`.

pub mod apps;
pub mod auth;
pub mod backup;
pub mod builds;
pub mod keystores;
pub mod profiles;
pub mod repo;
pub mod settings;
pub mod sources;
pub mod tools;

use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, FromRequestParts, Request},
    http::{HeaderValue, Method, StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use axum_extra::extract::CookieJar;

use crate::{
    AppState, apk_files,
    auth::{Admin, SESSION_COOKIE, session_admin},
    error::ApiError,
    option_files,
};

/// A file download named `name`.
pub(crate) fn attachment(
    content_type: &'static str,
    name: &str,
    size: Option<u64>,
    body: Body,
) -> Result<Response, ApiError> {
    let disposition =
        HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(|e| ApiError::Internal(e.into()))?;
    let mut response = (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        body,
    )
        .into_response();
    if let Some(size) = size {
        response
            .headers_mut()
            .insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    }
    Ok(response)
}

/// Keeps a response holding secrets out of caches.
pub(crate) fn private(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Header every non-GET API request must carry. Browsers can't add custom
/// headers to cross-site requests without a CORS preflight, which we never
/// allow, so this blocks CSRF.
pub const CSRF_HEADER: &str = "x-supermorph-csrf";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/setup/status", get(auth::setup_status))
        .route("/setup", post(auth::setup))
        .route(
            "/setup/restore",
            post(backup::restore).layer(DefaultBodyLimit::max(crate::backup::MAX_BACKUP_BYTES + 64 * 1024)),
        )
        .route("/backup", post(backup::export))
        .route("/tools/desktop", get(tools::desktop))
        .route("/tools/desktop/update", post(tools::update_desktop))
        .route("/tools/desktop/activate", post(tools::activate_desktop))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/sources", get(sources::list).post(sources::create))
        .route(
            "/sources/{id}",
            get(sources::get).patch(sources::update).delete(sources::delete),
        )
        .route("/sources/{id}/refresh", post(sources::refresh))
        .route("/sources/{id}/apply-update", post(sources::apply_update))
        .route("/sources/{id}/bundle", get(sources::bundle))
        .route("/apps", get(apps::list).post(apps::create))
        .route("/apps/available", get(apps::available))
        .route("/apps/{id}", get(apps::get).patch(apps::update).delete(apps::delete))
        .route("/apps/{id}/profiles", post(apps::create_profile))
        .route("/apps/{id}/signer", delete(apps::clear_signer))
        .route("/apps/{id}/versions", get(apps::app_versions))
        .route("/apps/{id}/check", post(apps::check_app))
        .route("/apps/{id}/icon", get(apps::icon))
        .route("/settings", get(settings::get))
        .route("/settings/automation", put(settings::set_automation))
        .route("/settings/builds", put(settings::set_builds))
        .route("/settings/play", put(settings::set_play).delete(settings::delete_play))
        .route("/settings/play/token", post(settings::export_play))
        .route("/check", post(settings::check))
        .route(
            "/profiles/{id}",
            get(profiles::get).patch(profiles::update).delete(profiles::delete),
        )
        .route(
            "/profiles/{id}/selection",
            get(profiles::selection).put(profiles::save_selection),
        )
        .route("/profiles/{id}/selection/reset", post(profiles::reset_selection))
        .route(
            "/profiles/{id}/option-files",
            post(profiles::upload_option_file).layer(DefaultBodyLimit::max(option_files::MAX_BYTES + 64 * 1024)),
        )
        .route("/option-files/{id}", delete(profiles::delete_option_file))
        .route(
            "/apps/{id}/apks",
            get(builds::list_apks)
                .post(builds::upload_apk)
                .layer(DefaultBodyLimit::max(apk_files::MAX_BYTES as usize + 64 * 1024)),
        )
        .route("/apks/{id}", delete(builds::delete_apk))
        .route("/profiles/{id}/build", post(builds::start))
        .route("/builds", get(builds::list))
        .route("/builds/{id}", get(builds::get).delete(builds::delete))
        .route("/builds/{id}/log", get(builds::log))
        .route("/builds/{id}/apk", get(builds::artifact))
        .route("/builds/{id}/rebuild", post(builds::rebuild))
        .route("/builds/{id}/cancel", post(builds::cancel))
        .route(
            "/agents",
            get(crate::agents::list)
                .post(crate::agents::create)
                .put(crate::agents::enable),
        )
        .route("/agents/{id}", delete(crate::agents::revoke))
        .route(
            "/notifications",
            get(crate::notifications::list).post(crate::notifications::change),
        )
        .route("/notifications/preferences", put(crate::notifications::save))
        .route("/events", get(builds::events))
        .route("/keystore", get(keystores::status))
        .route(
            "/keystore/{purpose}",
            put(keystores::upload).layer(DefaultBodyLimit::max(crate::signing::MAX_KEYSTORE_BYTES + 64 * 1024)),
        )
        .route("/keystore/{purpose}/file", get(keystores::file))
        .route("/keystore/{purpose}/secret", get(keystores::secret))
        .route("/public/downloads", get(builds::downloads))
        .route("/public/repo", get(repo::info))
        .route("/settings/repo", put(repo::set_settings))
        .fallback(|| async { ApiError::NotFound })
        .layer(middleware::from_fn(csrf_guard))
}

async fn csrf_guard(req: Request, next: Next) -> Result<Response, ApiError> {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !safe && !req.headers().contains_key(CSRF_HEADER) {
        return Err(ApiError::Forbidden("missing CSRF header"));
    }
    Ok(next.run(req).await)
}

/// Extractor that requires a logged-in admin.
pub struct AdminSession(pub Admin);

impl FromRequestParts<AppState> for AdminSession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar.get(SESSION_COOKIE).ok_or(ApiError::Unauthorized)?;
        let admin = session_admin(&state.db, token.value())
            .await?
            .ok_or(ApiError::Unauthorized)?;
        Ok(Self(admin))
    }
}
