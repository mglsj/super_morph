mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TestApp, spawn};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use supermorph::notifications;
use tower::ServiceExt;

async fn rpc(t: &TestApp, token: &str, method: &str, params: Value) -> (StatusCode, Value) {
    rpc_at(t, "localhost", token, method, params).await
}

async fn rpc_at(t: &TestApp, host: &str, token: &str, method: &str, params: Value) -> (StatusCode, Value) {
    let req = Request::post("/mcp")
        .header("host", host)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string(),
        ))
        .unwrap();
    let response = t.router.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let data = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&data).unwrap_or_default())
}

#[tokio::test]
async fn scoped_agents_are_opt_in_audited_expiring_and_revocable() {
    let t = spawn().await;
    let c = t.setup().await;
    assert_eq!(rpc(&t, "invalid", "ping", json!({})).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        t.call("GET", "/api/agents", None, None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        t.call("PUT", "/api/agents", Some(json!({"enabled":true})), Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(rpc(&t, "invalid", "ping", json!({})).await.0, StatusCode::UNAUTHORIZED);
    let r = t
        .call(
            "POST",
            "/api/agents",
            Some(json!({"name":"test","days":1,"scopes":["read"]})),
            Some(&c),
        )
        .await;
    let token = r.body["token"].as_str().unwrap();
    let tools = rpc(&t, token, "tools/list", json!({})).await.1;
    let tools = tools["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "list_apps"));
    assert!(!tools.iter().any(|t| t["name"] == "rebuild"));
    let denied = rpc(
        &t,
        token,
        "tools/call",
        json!({"name":"trigger_build","arguments":{"profile_id":1}}),
    )
    .await
    .1;
    assert_eq!(denied["error"]["message"], "Scope denied");
    let invalid = rpc(
        &t,
        token,
        "tools/call",
        json!({"name":"get_app","arguments":{"app_id":0}}),
    )
    .await
    .1;
    assert_eq!(invalid["error"]["code"], -32602);
    let audit = t.call("GET", "/api/agents", None, Some(&c)).await.body;
    assert_eq!(audit["audit"][0]["result"], "denied");
    assert!(!audit.to_string().contains(token));
    assert!(!audit.to_string().contains("digest"));
    sqlx::query("UPDATE agent_credentials SET expires_at=0")
        .execute(&t.state.db)
        .await
        .unwrap();
    assert_eq!(rpc(&t, token, "ping", json!({})).await.0, StatusCode::UNAUTHORIZED);
    sqlx::query("UPDATE agent_credentials SET expires_at=unixepoch()+600")
        .execute(&t.state.db)
        .await
        .unwrap();
    // A LAN address works without BASE_URL; a host name could be a rebound one.
    assert_eq!(
        rpc_at(&t, "192.168.0.19:8080", token, "ping", json!({})).await.0,
        StatusCode::OK
    );
    assert_eq!(
        rpc_at(&t, "[fd00::1]", token, "ping", json!({})).await.0,
        StatusCode::OK
    );
    assert_eq!(
        rpc_at(&t, "attacker.example", token, "ping", json!({})).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        t.call("DELETE", "/api/agents/1", None, Some(&c)).await.status,
        StatusCode::OK
    );
    assert_eq!(rpc(&t, token, "ping", json!({})).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        t.call("DELETE", "/api/agents/99", None, Some(&c)).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn notifications_are_private_deduplicated_and_preserve_dismissals() {
    let t = spawn().await;
    let c = t.setup().await;
    let s = &t.state;
    assert_eq!(
        t.call("GET", "/api/notifications", None, None).await.status,
        StatusCode::UNAUTHORIZED
    );
    let put = || notifications::put(s, "check", "check", "Update failed", "Retry", "/settings", true);
    put().await.unwrap();
    let feed = || notifications::feed(s, Default::default());
    let before = feed().await.unwrap();
    assert_eq!(before["unread"], 1);
    let id = before["items"][0]["id"].as_i64();
    notifications::mark(s, "dismiss", id).await.unwrap();
    put().await.unwrap();
    assert_eq!(feed().await.unwrap()["items"], json!([]));
    notifications::mark(s, "restore", id).await.unwrap();
    assert_eq!(feed().await.unwrap()["unread"], 0);
    notifications::mark(s, "unread", id).await.unwrap();
    let filtered = t
        .call("GET", "/api/notifications?view=attention&q=failed", None, Some(&c))
        .await;
    assert_eq!(filtered.body["items"].as_array().unwrap().len(), 1);
    let count = t.call("GET", "/api/notifications?limit=0", None, Some(&c)).await.body;
    assert_eq!((count["unread"].clone(), count["items"].clone()), (json!(1), json!([])));
    notifications::mark(s, "read_all", None).await.unwrap();
    assert_eq!(feed().await.unwrap()["unread"], 0);
    sqlx::query("UPDATE notifications SET updated_at=0")
        .execute(&s.db)
        .await
        .unwrap();
    notifications::reconcile(s).await.unwrap();
    assert_eq!(feed().await.unwrap()["items"].as_array().unwrap().len(), 1);
    notifications::clear(s, "check").await.unwrap();
    assert!(feed().await.unwrap()["items"][0]["resolved_at"].is_number());
    put().await.unwrap();
    assert_eq!(feed().await.unwrap()["unread"], 1);
}
#[tokio::test]
async fn missing_apk_clears_after_upload_and_rebuild_recovers() {
    let t = spawn().await;
    let c = t.setup().await;
    t.official_bundle(&c, "v1", json!([common::yt_patch("Test", true, json!([]))]))
        .await;
    let app = t
        .call(
            "POST",
            "/api/apps",
            Some(json!({"package_name":common::YOUTUBE})),
            Some(&c),
        )
        .await
        .body;
    let profile = app["profiles"][0]["id"].as_i64().unwrap();
    let s = &t.state;
    notifications::reconcile(s).await.unwrap();
    let feed = || notifications::feed(s, Default::default());
    let before = feed().await.unwrap();
    assert!(before["items"].as_array().unwrap().iter().any(|r| r["kind"] == "apk"));
    let build = || supermorph::builds::enqueue(s, profile, supermorph::builds::BuildTrigger::Manual, None);
    let mut failed = vec![];
    for _ in 0..2 {
        let b = build().await.unwrap();
        assert_eq!(t.wait_build(b.id, &c).await["status"], "failed");
        failed.push(b.id);
    }
    // Pruning the failed build a notice points at keeps the failure open.
    sqlx::query("DELETE FROM build WHERE id = ?")
        .bind(failed[1])
        .execute(&s.db)
        .await
        .unwrap();
    let open = feed().await.unwrap();
    let failure = open["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "failure")
        .unwrap()
        .clone();
    assert!(failure["resolved_at"].is_null());
    assert_eq!(failure["href"], format!("/builds/{}", failed[0]));
    assert_eq!(
        feed().await.unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["kind"] == "failure")
            .count(),
        1
    );
    let path = format!("/api/apps/{}/apks", app["id"]);
    assert_eq!(
        t.upload(&path, "yt.apk", &common::apk(common::YOUTUBE, "20.1.0"), &c)
            .await
            .status,
        StatusCode::OK
    );
    notifications::reconcile(s).await.unwrap();
    let b = build().await.unwrap();
    assert_eq!(t.wait_build(b.id, &c).await["status"], "succeeded");
    let after = feed().await.unwrap();
    let items = after["items"].as_array().unwrap();
    for kind in ["apk", "failure"] {
        assert!(
            items
                .iter()
                .filter(|r| r["kind"] == kind)
                .all(|r| r["resolved_at"].is_number())
        );
    }
    assert!(items.iter().any(|r| r["kind"] == "recovery"));
}
