//! Patch sources: adding, refreshing, pinning, signature checks, browsing.

mod common;

use axum::http::StatusCode;
use common::{OFFICIAL_REPO, OFFICIAL_SIGNER, bundle_bytes, spawn};
use serde_json::{Value, json};

fn source<'a>(list: &'a Value, repo: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|s| s["repo"] == repo)
        .unwrap_or_else(|| panic!("no source {repo}"))
}

#[tokio::test]
async fn requires_login() {
    let t = spawn().await;
    t.setup().await;
    assert_eq!(
        t.call("GET", "/api/sources", None, None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        t.call("POST", "/api/sources/1/refresh", None, None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn official_source_is_preconfigured() {
    let t = spawn().await;
    let c = t.setup().await;
    let r = t.call("GET", "/api/sources", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::OK);
    let s = source(&r.body, OFFICIAL_REPO);
    assert_eq!(s["official"], true);
    assert_eq!(s["pinned_signer"], OFFICIAL_SIGNER);
    assert!(s["bundle"].is_null());
}

#[tokio::test]
async fn refresh_pins_latest_stable_and_reads_patches() {
    let t = spawn().await;
    let c = t.setup().await;
    t.github.publish(
        OFFICIAL_REPO,
        "v1.0.0",
        false,
        "patches-1.0.0.mpp",
        bundle_bytes("1.0.0", Some(OFFICIAL_SIGNER)),
    );
    t.github.publish(
        OFFICIAL_REPO,
        "v1.1.0-dev.1",
        true,
        "patches-1.1.0-dev.1.mpp",
        bundle_bytes("1.1.0-dev.1", Some(OFFICIAL_SIGNER)),
    );

    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["pinned_tag"], "v1.0.0");
    assert_eq!(r.body["latest_tag"], "v1.0.0");
    assert_eq!(r.body["update_available"], false);
    assert_eq!(r.body["bundle"]["version"], "1.0.0");
    assert_eq!(r.body["bundle"]["patch_count"], 2);
    assert!(r.body["last_error"].is_null());

    let b = t.call("GET", "/api/sources/1/bundle", None, Some(&c)).await;
    assert_eq!(b.status, StatusCode::OK, "{:?}", b.body);
    assert_eq!(b.body["patches"].as_array().unwrap().len(), 2);
    assert_eq!(b.body["packages"][0]["package_name"], "com.google.android.youtube");
    assert_eq!(b.body["packages"][0]["recommended_version"], "20.1.0");
    assert_eq!(b.body["manifest"]["version"], "1.0.0");
}

#[tokio::test]
async fn prerelease_toggle_follows_dev_releases() {
    let t = spawn().await;
    let c = t.setup().await;
    t.github.publish(
        OFFICIAL_REPO,
        "v1.0.0",
        false,
        "p.mpp",
        bundle_bytes("1.0.0", Some(OFFICIAL_SIGNER)),
    );
    t.github.publish(
        OFFICIAL_REPO,
        "v1.1.0-dev.1",
        true,
        "p.mpp",
        bundle_bytes("1.1.0-dev.1", Some(OFFICIAL_SIGNER)),
    );

    let r = t
        .call("PATCH", "/api/sources/1", Some(json!({"prerelease": true})), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.body["pinned_tag"], "v1.1.0-dev.1");
}

#[tokio::test]
async fn new_release_is_offered_not_applied_until_asked() {
    let t = spawn().await;
    let c = t.setup().await;
    t.github.publish(
        OFFICIAL_REPO,
        "v1.0.0",
        false,
        "p.mpp",
        bundle_bytes("1.0.0", Some(OFFICIAL_SIGNER)),
    );
    t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;

    t.github.publish(
        OFFICIAL_REPO,
        "v1.2.0",
        false,
        "p.mpp",
        bundle_bytes("1.2.0", Some(OFFICIAL_SIGNER)),
    );
    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.body["pinned_tag"], "v1.0.0");
    assert_eq!(r.body["latest_tag"], "v1.2.0");
    assert_eq!(r.body["update_available"], true);
    assert_eq!(r.body["bundle"]["version"], "1.0.0");

    let r = t.call("POST", "/api/sources/1/apply-update", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["pinned_tag"], "v1.2.0");
    assert_eq!(r.body["update_available"], false);
    assert_eq!(r.body["bundle"]["version"], "1.2.0");
}

#[tokio::test]
async fn official_bundle_with_wrong_signer_is_rejected() {
    let t = spawn().await;
    let c = t.setup().await;
    t.github.publish(
        OFFICIAL_REPO,
        "v1.0.0",
        false,
        "p.mpp",
        bundle_bytes("1.0.0", Some("attackerKey=")),
    );

    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY, "{:?}", r.body);
    assert!(r.body["error"].as_str().unwrap().contains("sign"), "{:?}", r.body);

    let list = t.call("GET", "/api/sources", None, Some(&c)).await;
    let s = source(&list.body, OFFICIAL_REPO);
    assert!(s["bundle"].is_null());
    assert!(s["last_error"].as_str().unwrap().contains("sign"));
    assert_eq!(
        t.call("GET", "/api/sources/1/bundle", None, Some(&c)).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn unsigned_official_bundle_is_rejected() {
    let t = spawn().await;
    let c = t.setup().await;
    t.github
        .publish(OFFICIAL_REPO, "v1.0.0", false, "p.mpp", bundle_bytes("1.0.0", None));
    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn custom_source_pins_signer_on_first_use() {
    let t = spawn().await;
    let c = t.setup().await;
    let r = t
        .call(
            "POST",
            "/api/sources",
            Some(json!({"repo": "https://github.com/someone/my-patches.git"})),
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["repo"], "someone/my-patches");
    assert_eq!(r.body["name"], "my-patches");
    let id = r.body["id"].as_i64().unwrap();

    t.github.publish(
        "someone/my-patches",
        "v1",
        false,
        "p.mpp",
        bundle_bytes("1", Some("keyA=")),
    );
    let r = t
        .call("POST", &format!("/api/sources/{id}/refresh"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["pinned_signer"], "keyA=");

    t.github.publish(
        "someone/my-patches",
        "v2",
        false,
        "p.mpp",
        bundle_bytes("2", Some("keyB=")),
    );
    t.call("POST", &format!("/api/sources/{id}/refresh"), None, Some(&c))
        .await;
    let r = t
        .call("POST", &format!("/api/sources/{id}/apply-update"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY, "{:?}", r.body);

    // Still on the old, trusted bundle.
    let list = t.call("GET", "/api/sources", None, Some(&c)).await;
    assert_eq!(source(&list.body, "someone/my-patches")["bundle"]["version"], "1");
    assert_eq!(source(&list.body, "someone/my-patches")["pinned_tag"], "v1");
}

#[tokio::test]
async fn unsigned_custom_bundles_are_allowed_but_flagged() {
    let t = spawn().await;
    let c = t.setup().await;
    let id = t
        .call("POST", "/api/sources", Some(json!({"repo": "a/b"})), Some(&c))
        .await
        .body["id"]
        .as_i64()
        .unwrap();
    t.github.publish("a/b", "v1", false, "p.mpp", bundle_bytes("1", None));
    let r = t
        .call("POST", &format!("/api/sources/{id}/refresh"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert!(r.body["pinned_signer"].is_null());
    assert!(r.body["bundle"]["signer"].is_null());
}

#[tokio::test]
async fn adding_sources_validates_input() {
    let t = spawn().await;
    let c = t.setup().await;
    let bad = t
        .call("POST", "/api/sources", Some(json!({"repo": "not a repo"})), Some(&c))
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let dup = t
        .call("POST", "/api/sources", Some(json!({"repo": OFFICIAL_REPO})), Some(&c))
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);
    let named = t
        .call(
            "POST",
            "/api/sources",
            Some(json!({"repo": "x/y", "name": "  Mine  "})),
            Some(&c),
        )
        .await;
    assert_eq!(named.body["name"], "Mine");
}

#[tokio::test]
async fn refresh_without_releases_reports_error() {
    let t = spawn().await;
    let c = t.setup().await;
    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    assert!(r.body["error"].as_str().unwrap().contains(".mpp"), "{:?}", r.body);
}

#[tokio::test]
async fn delete_custom_but_not_official() {
    let t = spawn().await;
    let c = t.setup().await;
    let id = t
        .call("POST", "/api/sources", Some(json!({"repo": "a/b"})), Some(&c))
        .await
        .body["id"]
        .as_i64()
        .unwrap();
    t.github.publish("a/b", "v1", false, "p.mpp", bundle_bytes("1", None));
    t.call("POST", &format!("/api/sources/{id}/refresh"), None, Some(&c))
        .await;

    assert_eq!(
        t.call("DELETE", &format!("/api/sources/{id}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        t.call("DELETE", "/api/sources/1", None, Some(&c)).await.status,
        StatusCode::CONFLICT
    );
    let list = t.call("GET", "/api/sources", None, Some(&c)).await;
    assert_eq!(list.body.as_array().unwrap().len(), 1);
    assert_eq!(
        t.call("DELETE", "/api/sources/999", None, Some(&c)).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn disabled_source_can_be_toggled() {
    let t = spawn().await;
    let c = t.setup().await;
    let r = t
        .call(
            "PATCH",
            "/api/sources/1",
            Some(json!({"enabled": false, "name": "Official"})),
            Some(&c),
        )
        .await;
    assert_eq!(r.body["enabled"], false);
    assert_eq!(r.body["name"], "Official");
    let blank = t
        .call("PATCH", "/api/sources/1", Some(json!({"name": "  "})), Some(&c))
        .await;
    assert_eq!(blank.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn reused_asset_name_does_not_overwrite_pinned_bundle() {
    let t = spawn().await;
    let c = t.setup().await;
    t.github.publish(
        OFFICIAL_REPO,
        "v1.0.0",
        false,
        "patches.mpp",
        bundle_bytes("1.0.0", Some(OFFICIAL_SIGNER)),
    );
    t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    t.github.publish(
        OFFICIAL_REPO,
        "v1.1.0",
        false,
        "patches.mpp",
        bundle_bytes("1.1.0", Some(OFFICIAL_SIGNER)),
    );
    t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    t.call("POST", "/api/sources/1/apply-update", None, Some(&c)).await;

    let keys: Vec<(String,)> = sqlx::query_as("SELECT file_key FROM bundle ORDER BY tag")
        .fetch_all(&t.state.db)
        .await
        .unwrap();
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0].0, keys[1].0, "each release must have its own file");
    let files = t.state.config.files_dir();
    for (key,) in keys {
        assert!(files.join(&key).is_file(), "{key} missing");
    }
}

#[tokio::test]
async fn turning_prereleases_off_does_not_offer_a_downgrade() {
    let t = spawn().await;
    let c = t.setup().await;
    t.github.publish(
        OFFICIAL_REPO,
        "v1.0.0",
        false,
        "p.mpp",
        bundle_bytes("1.0.0", Some(OFFICIAL_SIGNER)),
    );
    t.github.publish(
        OFFICIAL_REPO,
        "v1.1.0-dev.1",
        true,
        "p.mpp",
        bundle_bytes("1.1.0-dev.1", Some(OFFICIAL_SIGNER)),
    );
    t.call("PATCH", "/api/sources/1", Some(json!({"prerelease": true})), Some(&c))
        .await;
    t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;

    t.call("PATCH", "/api/sources/1", Some(json!({"prerelease": false})), Some(&c))
        .await;
    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.body["pinned_tag"], "v1.1.0-dev.1");
    assert_eq!(r.body["latest_tag"], "v1.0.0");
    assert_eq!(r.body["update_available"], false);

    // The stable release that follows the pre-release is an update.
    t.github.publish(
        OFFICIAL_REPO,
        "v1.1.0",
        false,
        "p.mpp",
        bundle_bytes("1.1.0", Some(OFFICIAL_SIGNER)),
    );
    let r = t.call("POST", "/api/sources/1/refresh", None, Some(&c)).await;
    assert_eq!(r.body["update_available"], true);
}

#[tokio::test]
async fn get_one_source() {
    let t = spawn().await;
    let c = t.setup().await;
    let r = t.call("GET", "/api/sources/1", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["repo"], OFFICIAL_REPO);
    assert_eq!(
        t.call("GET", "/api/sources/999", None, Some(&c)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        t.call("GET", "/api/sources/1", None, None).await.status,
        StatusCode::UNAUTHORIZED
    );
}
