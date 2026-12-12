//! HTTP-level tests for first-run setup, login, sessions and CSRF.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use supermorph::{AppState, Config, app, auth};
use tempfile::TempDir;
use tower::ServiceExt;

struct TestApp {
    router: Router,
    state: AppState,
    _dir: TempDir,
}

async fn spawn() -> TestApp {
    let dir = TempDir::new().unwrap();
    let config = Config::for_data_dir(dir.path().to_path_buf());
    let state = AppState::init(config).await.unwrap();
    TestApp { router: app::router(state.clone()), state, _dir: dir }
}

struct Resp {
    status: StatusCode,
    cookie: Option<String>,
    body: Value,
}

impl TestApp {
    async fn call(&self, method: &str, path: &str, body: Option<Value>, cookie: Option<&str>) -> Resp {
        self.call_raw(method, path, body, cookie, true).await
    }

    async fn call_raw(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        cookie: Option<&str>,
        csrf: bool,
    ) -> Resp {
        let mut req = Request::builder().method(method).uri(path);
        if csrf {
            req = req.header("x-supermorph-csrf", "1");
        }
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let cookie = res
            .headers()
            .get(header::SET_COOKIE)
            .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_string());
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Resp { status, cookie, body }
    }

    async fn setup(&self) -> String {
        let r = self
            .call("POST", "/api/setup", Some(json!({"username":"admin","password":"correct horse"})), None)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        r.cookie.expect("setup sets a session cookie")
    }
}

#[tokio::test]
async fn healthz_is_ok() {
    let t = spawn().await;
    let r = t.call("GET", "/healthz", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn fresh_install_needs_setup() {
    let t = spawn().await;
    let r = t.call("GET", "/api/setup/status", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["needs_setup"], true);
}

#[tokio::test]
async fn setup_creates_admin_once_and_logs_in() {
    let t = spawn().await;
    let cookie = t.setup().await;

    let r = t.call("GET", "/api/setup/status", None, None).await;
    assert_eq!(r.body["needs_setup"], false);

    let me = t.call("GET", "/api/auth/me", None, Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["username"], "admin");

    let again = t
        .call("POST", "/api/setup", Some(json!({"username":"evil","password":"whatever123"})), None)
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn setup_rejects_weak_input() {
    let t = spawn().await;
    let short = t.call("POST", "/api/setup", Some(json!({"username":"admin","password":"short"})), None).await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST);
    let blank = t.call("POST", "/api/setup", Some(json!({"username":"  ","password":"long enough"})), None).await;
    assert_eq!(blank.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn login_checks_password() {
    let t = spawn().await;
    t.setup().await;

    let bad = t.call("POST", "/api/auth/login", Some(json!({"username":"admin","password":"wrong pass"})), None).await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    assert!(bad.cookie.is_none());

    let wrong_user = t
        .call("POST", "/api/auth/login", Some(json!({"username":"nobody","password":"correct horse"})), None)
        .await;
    assert_eq!(wrong_user.status, StatusCode::UNAUTHORIZED);

    let ok = t
        .call("POST", "/api/auth/login", Some(json!({"username":"admin","password":"correct horse"})), None)
        .await;
    assert_eq!(ok.status, StatusCode::OK);
    let cookie = ok.cookie.unwrap();
    assert_eq!(t.call("GET", "/api/auth/me", None, Some(&cookie)).await.status, StatusCode::OK);
}

#[tokio::test]
async fn me_requires_session() {
    let t = spawn().await;
    t.setup().await;
    assert_eq!(t.call("GET", "/api/auth/me", None, None).await.status, StatusCode::UNAUTHORIZED);
    let forged = t.call("GET", "/api/auth/me", None, Some("sm_session=deadbeef")).await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn logout_invalidates_session() {
    let t = spawn().await;
    let cookie = t.setup().await;
    let r = t.call("POST", "/api/auth/logout", None, Some(&cookie)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(t.call("GET", "/api/auth/me", None, Some(&cookie)).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn mutating_requests_need_csrf_header() {
    let t = spawn().await;
    let r = t
        .call_raw("POST", "/api/setup", Some(json!({"username":"admin","password":"correct horse"})), None, false)
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(t.call("GET", "/api/setup/status", None, None).await.body["needs_setup"], true);
}

#[tokio::test]
async fn expired_session_is_rejected() {
    let t = spawn().await;
    let cookie = t.setup().await;
    sqlx::query("UPDATE session SET expires_at = 0").execute(&t.state.db).await.unwrap();
    assert_eq!(t.call("GET", "/api/auth/me", None, Some(&cookie)).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn env_bootstrap_only_applies_without_admin() {
    let t = spawn().await;
    let created = auth::bootstrap_admin(&t.state.db, Some("boot"), "bootstrap pw").await.unwrap();
    assert!(created);
    let ok = t
        .call("POST", "/api/auth/login", Some(json!({"username":"boot","password":"bootstrap pw"})), None)
        .await;
    assert_eq!(ok.status, StatusCode::OK);

    // A second bootstrap with different credentials must not overwrite.
    let created = auth::bootstrap_admin(&t.state.db, Some("other"), "other password").await.unwrap();
    assert!(!created);
    let r = t
        .call("POST", "/api/auth/login", Some(json!({"username":"other","password":"other password"})), None)
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn env_bootstrap_with_invalid_values_is_ignored_once_admin_exists() {
    let t = spawn().await;
    t.setup().await;
    // Too short to be valid, but there is already an admin, so it must be
    // ignored rather than failing server start.
    let created = auth::bootstrap_admin(&t.state.db, Some("boot"), "short").await.unwrap();
    assert!(!created);
}

#[tokio::test]
async fn reset_admin_without_username_keeps_the_name() {
    let t = spawn().await;
    t.setup().await;
    auth::reset_admin(&t.state.db, None, "brand new password").await.unwrap();
    let r = t
        .call("POST", "/api/auth/login", Some(json!({"username":"admin","password":"brand new password"})), None)
        .await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn login_returns_stored_username() {
    let t = spawn().await;
    t.setup().await;
    let r = t
        .call("POST", "/api/auth/login", Some(json!({"username":"  admin ","password":"correct horse"})), None)
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["username"], "admin");
}

#[tokio::test]
async fn reset_admin_replaces_credentials_and_kills_sessions() {
    let t = spawn().await;
    let cookie = t.setup().await;
    auth::reset_admin(&t.state.db, Some("newadmin"), "brand new password").await.unwrap();

    assert_eq!(t.call("GET", "/api/auth/me", None, Some(&cookie)).await.status, StatusCode::UNAUTHORIZED);
    let old = t
        .call("POST", "/api/auth/login", Some(json!({"username":"admin","password":"correct horse"})), None)
        .await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new = t
        .call("POST", "/api/auth/login", Some(json!({"username":"newadmin","password":"brand new password"})), None)
        .await;
    assert_eq!(new.status, StatusCode::OK);
}

#[tokio::test]
async fn reset_admin_works_on_fresh_install() {
    let t = spawn().await;
    auth::reset_admin(&t.state.db, None, "fresh password").await.unwrap();
    assert_eq!(t.call("GET", "/api/setup/status", None, None).await.body["needs_setup"], false);
}

#[tokio::test]
async fn unknown_api_route_is_json_404_not_spa() {
    let t = spawn().await;
    let r = t.call("GET", "/api/nope", None, None).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}
