//! JSON API under `/api`.

pub mod auth;
pub mod sources;

use axum::{
    Router,
    extract::{FromRequestParts, Request},
    http::{Method, request::Parts},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
};
use axum_extra::extract::CookieJar;

use crate::{
    AppState,
    auth::{Admin, SESSION_COOKIE, session_admin},
    error::ApiError,
};

/// Header every non-GET API request must carry. Browsers can't add custom
/// headers to cross-site requests without a CORS preflight, which we never
/// allow, so this blocks CSRF.
pub const CSRF_HEADER: &str = "x-supermorph-csrf";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/setup/status", get(auth::setup_status))
        .route("/setup", post(auth::setup))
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
