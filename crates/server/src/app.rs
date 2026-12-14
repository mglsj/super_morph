use axum::{Router, routing::get};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::{AppState, api};

/// The full HTTP app: health check, JSON API, and the SvelteKit SPA with
/// `index.html` as the fallback for client-side routes.
pub fn router(state: AppState) -> Router {
    let web_dir = &state.config.web_dir;
    let spa = ServeDir::new(web_dir).fallback(ServeFile::new(web_dir.join("index.html")));
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .nest("/api", api::router())
        .route("/dl/{id}/{name}", get(api::builds::download_file))
        .route("/repo/{name}", get(api::repo::file))
        .route("/repo/{folder}/{name}", get(api::repo::icon))
        .route("/obtainium.json", get(api::repo::obtainium))
        .fallback_service(spa)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
