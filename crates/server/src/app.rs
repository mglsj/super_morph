use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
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
    let spa = Router::new()
        .fallback_service(spa)
        .layer(middleware::from_fn(web_cache));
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

/// Hashed build files never change, so browsers keep them. Everything else
/// (the pages) is checked each time: after an upgrade a cached page would
/// keep loading the old build's files.
async fn web_cache(req: Request, next: Next) -> Response {
    let immutable = req.uri().path().starts_with("/_app/immutable/");
    let mut res = next.run(req).await;
    let value = if immutable {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    res
}
