//! Apps, build profiles and the patch selection.

mod common;

use axum::http::StatusCode;
use common::{TestApp, YOUTUBE, option, spawn, yt_patch};
use serde_json::{Value, json};

fn universal(name: &str, default: bool) -> Value {
    json!({"name": name, "description": null, "default": default, "category": null, "compatiblePackages": null,
        "dependencies": [], "options": []})
}

/// Logged-in app with a pinned official bundle and YouTube added.
async fn with_youtube(patches: Value) -> (TestApp, String, i64, i64) {
    let t = spawn().await;
    let c = t.setup().await;
    t.official_bundle(&c, "v1", patches).await;
    let r = t
        .call("POST", "/api/apps", Some(json!({"package_name": YOUTUBE})), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let app = r.body["id"].as_i64().unwrap();
    let profile = r.body["profiles"][0]["id"].as_i64().unwrap();
    (t, c, app, profile)
}

fn patch_states(sel: &Value) -> &Vec<Value> {
    sel["sources"][0]["resolved"]["patches"].as_array().unwrap()
}

fn selected_names(sel: &Value) -> Vec<String> {
    patch_states(sel)
        .iter()
        .filter(|p| p["selected"] == true)
        .map(|p| p["info"]["name"].as_str().unwrap().to_string())
        .collect()
}

fn state<'a>(sel: &'a Value, name: &str) -> &'a Value {
    patch_states(sel)
        .iter()
        .find(|p| p["info"]["name"] == name)
        .unwrap_or_else(|| panic!("no patch {name}"))
}

#[tokio::test]
async fn lists_packages_available_from_sources() {
    let t = spawn().await;
    let c = t.setup().await;
    t.official_bundle(
        &c,
        "v1",
        json!([yt_patch("Hide ads", true, json!([])), universal("Spoof", false)]),
    )
    .await;
    let r = t.call("GET", "/api/apps/available", None, Some(&c)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body[0]["package_name"], YOUTUBE);
    assert_eq!(r.body[0]["name"], "YouTube");
    assert_eq!(r.body[0]["recommended_version"], "20.1.0");
    assert_eq!(r.body[0]["sources"][0]["name"], "Morphe");
}

#[tokio::test]
async fn adding_an_app_creates_a_default_profile() {
    let (t, c, app, _) = with_youtube(json!([yt_patch("Hide ads", true, json!([]))])).await;
    let r = t.call("GET", &format!("/api/apps/{app}"), None, Some(&c)).await;
    assert_eq!(r.body["name"], "YouTube");
    assert_eq!(r.body["icon_color"], "#FF0033");
    let p = &r.body["profiles"][0];
    assert_eq!(p["name"], "Default");
    assert_eq!(p["version_mode"], "recommended");
    assert_eq!(p["abis"], json!(["arm64-v8a", "armeabi-v7a", "x86_64", "x86"]));
    assert_eq!(p["source_ids"], json!([1]));

    let dup = t
        .call("POST", "/api/apps", Some(json!({"package_name": YOUTUBE})), Some(&c))
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);
    let bad = t
        .call(
            "POST",
            "/api/apps",
            Some(json!({"package_name": "not a package"})),
            Some(&c),
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let custom = t
        .call(
            "POST",
            "/api/apps",
            Some(json!({"package_name": "org.example.app", "name": "Example"})),
            Some(&c),
        )
        .await;
    assert_eq!(custom.status, StatusCode::OK, "{:?}", custom.body);
    assert_eq!(custom.body["name"], "Example");
    assert_eq!(
        t.call("GET", "/api/apps", None, Some(&c))
            .await
            .body
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn fresh_selection_uses_defaults() {
    let (t, c, _, p) = with_youtube(json!([
        yt_patch("Hide ads", true, json!([])),
        yt_patch("Experimental thing", false, json!([])),
        universal("Spoof", false),
        universal("Universal on", true)
    ]))
    .await;
    let r = t
        .call("GET", &format!("/api/profiles/{p}/selection"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(selected_names(&r.body), ["Hide ads", "Universal on"]);
    assert_eq!(r.body["target_version"], "20.1.0");
    assert_eq!(r.body["sources"][0]["bundle_version"], "v1");
}

#[tokio::test]
async fn saved_selection_survives_a_bundle_update() {
    let opts = json!([
        option("theme", "String", json!("dark"), None),
        option("count", "Int", json!(1), None)
    ]);
    let (t, c, _, p) = with_youtube(json!([
        yt_patch("Hide ads", true, opts.clone()),
        yt_patch("Off by default", false, json!([])),
        yt_patch("Will be removed", true, json!([]))
    ]))
    .await;
    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v1",
        "selected": ["Off by default", "Will be removed"],
        "options": {"Hide ads": {"theme": "light", "count": 1}}}]});
    let r = t
        .call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(selected_names(&r.body), ["Off by default", "Will be removed"]);

    // New bundle: one patch removed, two added, and "count" became a String option.
    let opts2 = json!([
        option("theme", "String", json!("dark"), None),
        option("count", "String", json!("1"), None)
    ]);
    t.official_bundle(
        &c,
        "v2",
        json!([
            yt_patch("Hide ads", true, opts2),
            yt_patch("Off by default", false, json!([])),
            yt_patch("New on", true, json!([])),
            yt_patch("New off", false, json!([]))
        ]),
    )
    .await;
    let r = t
        .call("GET", &format!("/api/profiles/{p}/selection"), None, Some(&c))
        .await;
    // "Hide ads" stays off (it was deliberately deselected); "New on" arrives on.
    assert_eq!(selected_names(&r.body), ["Off by default", "New on"]);
    assert_eq!(state(&r.body, "New on")["is_new"], true);
    assert_eq!(state(&r.body, "New off")["is_new"], true);
    assert_eq!(state(&r.body, "Hide ads")["is_new"], false);
    assert_eq!(r.body["sources"][0]["resolved"]["removed"], json!(["Will be removed"]));
    let theme = &state(&r.body, "Hide ads")["options"][0];
    assert_eq!(
        (theme["value"].clone(), theme["changed"].clone()),
        (json!("light"), json!(true))
    );

    // A save still made against v1 is refused: it would mark v2's new patches as seen.
    let stale = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": [], "options": {}}]});
    let r = t
        .call("PUT", &format!("/api/profiles/{p}/selection"), Some(stale), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.body);

    // Saving against v2 keeps the removed patch's row...
    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v2",
        "selected": ["Off by default", "New on"], "options": {}}]});
    let r = t
        .call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["sources"][0]["resolved"]["removed"], json!(["Will be removed"]));

    // ...so when it comes back it is still selected, not new.
    t.official_bundle(
        &c,
        "v3",
        json!([
            yt_patch("Off by default", false, json!([])),
            yt_patch("Will be removed", true, json!([]))
        ]),
    )
    .await;
    let r = t
        .call("GET", &format!("/api/profiles/{p}/selection"), None, Some(&c))
        .await;
    assert_eq!(selected_names(&r.body), ["Off by default", "Will be removed"]);
    assert_eq!(state(&r.body, "Will be removed")["is_new"], false);
}

#[tokio::test]
async fn invalid_stored_option_falls_back_with_a_warning() {
    let (t, c, _, p) = with_youtube(json!([yt_patch(
        "Hide ads",
        true,
        json!([option("count", "Int", json!(1), None)])
    )]))
    .await;
    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": ["Hide ads"], "options": {"Hide ads": {"count": 5}}}]});
    t.call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
        .await;
    t.official_bundle(
        &c,
        "v2",
        json!([yt_patch(
            "Hide ads",
            true,
            json!([option("count", "Boolean", json!(false), None)])
        )]),
    )
    .await;
    let r = t
        .call("GET", &format!("/api/profiles/{p}/selection"), None, Some(&c))
        .await;
    let count = &state(&r.body, "Hide ads")["options"][0];
    assert_eq!(count["value"], false);
    assert_eq!(count["changed"], false);
    assert!(count["warning"].as_str().unwrap().contains("reset"));
}

#[tokio::test]
async fn saving_rejects_bad_input() {
    let (t, c, _, p) = with_youtube(json!([yt_patch(
        "Hide ads",
        true,
        json!([option("count", "Int", json!(1), None)])
    )]))
    .await;
    let put = |body: Value| {
        let t = &t;
        let c = c.clone();
        async move {
            t.call("PUT", &format!("/api/profiles/{p}/selection"), Some(body), Some(&c))
                .await
                .status
        }
    };
    let unknown_patch =
        json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": ["Nope"], "options": {}}]});
    assert_eq!(put(unknown_patch).await, StatusCode::BAD_REQUEST);
    let bad_value = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": [], "options": {"Hide ads": {"count": "x"}}}]});
    assert_eq!(put(bad_value).await, StatusCode::BAD_REQUEST);
    let other_source = json!({"sources": [{"source_id": 99, "bundle_version": "v1", "selected": [], "options": {}}]});
    assert_eq!(put(other_source).await, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn reset_returns_to_defaults() {
    let (t, c, _, p) = with_youtube(json!([yt_patch("A", true, json!([])), yt_patch("B", false, json!([]))])).await;
    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": ["B"], "options": {}}]});
    t.call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
        .await;
    let r = t
        .call(
            "POST",
            &format!("/api/profiles/{p}/selection/reset"),
            Some(json!({})),
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(selected_names(&r.body), ["A"]);
}

#[tokio::test]
async fn profile_settings_are_validated() {
    let (t, c, _, p) = with_youtube(json!([yt_patch("A", true, json!([]))])).await;
    let url = format!("/api/profiles/{p}");
    let ok = t
        .call(
            "PATCH",
            &url,
            Some(json!({"version_mode": "pinned", "pinned_version": "20.2.0",
            "allow_experimental": true, "abis": ["arm64-v8a"], "name": "Mine"})),
            Some(&c),
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.body);
    assert_eq!(ok.body["abis"], json!(["arm64-v8a"]));

    // Duplicates are dropped and ABIs kept in their usual order.
    let dup = t
        .call(
            "PATCH",
            &url,
            Some(json!({"abis": ["x86", "arm64-v8a", "x86"], "source_ids": [1, 1]})),
            Some(&c),
        )
        .await;
    assert_eq!(dup.status, StatusCode::OK, "{:?}", dup.body);
    assert_eq!(dup.body["abis"], json!(["arm64-v8a", "x86"]));
    assert_eq!(dup.body["source_ids"], json!([1]));
    assert_eq!(ok.body["name"], "Mine");
    let sel = t
        .call("GET", &format!("/api/profiles/{p}/selection"), None, Some(&c))
        .await;
    assert_eq!(sel.body["target_version"], "20.2.0");

    for bad in [
        json!({"abis": []}),
        json!({"abis": ["mips"]}),
        json!({"version_mode": "pinned", "pinned_version": ""}),
        json!({"version_mode": "newest"}),
        json!({"source_ids": [42]}),
        json!({"source_ids": [1, 42]}),
        json!({"name": " "}),
    ] {
        let r = t.call("PATCH", &url, Some(bad.clone()), Some(&c)).await;
        assert!(r.status.is_client_error(), "{bad} gave {}", r.status);
    }
}

#[tokio::test]
async fn extra_profiles_can_copy_another() {
    let (t, c, app, p) = with_youtube(json!([yt_patch("A", true, json!([])), yt_patch("B", false, json!([]))])).await;
    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": ["B"], "options": {}}]});
    t.call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
        .await;
    t.call(
        "PATCH",
        &format!("/api/profiles/{p}"),
        Some(json!({"abis": ["x86"]})),
        Some(&c),
    )
    .await;

    let r = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Copy", "copy_from": p})),
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["abis"], json!(["x86"]));
    let copy = r.body["id"].as_i64().unwrap();
    let sel = t
        .call("GET", &format!("/api/profiles/{copy}/selection"), None, Some(&c))
        .await;
    assert_eq!(selected_names(&sel.body), ["B"]);

    let dup = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Copy"})),
            Some(&c),
        )
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);
    let fresh = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Fresh"})),
            Some(&c),
        )
        .await;
    assert_eq!(fresh.body["abis"].as_array().unwrap().len(), 4);

    assert_eq!(
        t.call("DELETE", &format!("/api/profiles/{copy}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        t.call("DELETE", &format!("/api/apps/{app}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        t.call("GET", &format!("/api/profiles/{p}"), None, Some(&c))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn file_options_use_uploaded_files() {
    let (t, c, _, p) = with_youtube(json!([yt_patch(
        "Custom icon",
        false,
        json!([{"key": "icon", "title": "Icon", "description": null, "required": false, "type": "String",
            "default": null, "values": null, "kind": "Image", "allowedExtensions": ["png"]}])
    )]))
    .await;
    let up = t
        .upload(
            &format!("/api/profiles/{p}/option-files"),
            "icon.png",
            b"\x89PNG fake",
            &c,
        )
        .await;
    assert_eq!(up.status, StatusCode::OK, "{:?}", up.body);
    let marker = up.body["marker"].as_str().unwrap().to_string();
    assert!(marker.starts_with("sm-file:"));

    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": ["Custom icon"],
        "options": {"Custom icon": {"icon": marker}}}]});
    let r = t
        .call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["files"][0]["original_name"], "icon.png");
    assert_eq!(state(&r.body, "Custom icon")["options"][0]["value"], marker);

    // Markers must point at this profile's files.
    let forged = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": [], "options": {"Custom icon": {"icon": "sm-file:999"}}}]});
    let r = t
        .call("PUT", &format!("/api/profiles/{p}/selection"), Some(forged), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // The option only takes .png files.
    let gif = t
        .upload(&format!("/api/profiles/{p}/option-files"), "icon.gif", b"GIF89a", &c)
        .await;
    let gif_marker = gif.body["marker"].as_str().unwrap();
    let wrong = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": [],
        "options": {"Custom icon": {"icon": gif_marker}}}]});
    let r = t
        .call("PUT", &format!("/api/profiles/{p}/selection"), Some(wrong), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert!(r.body["error"].as_str().unwrap().contains("icon.gif"), "{:?}", r.body);

    // Deleting a file in use forgets the saved value, so the option is back to its default.
    let id = up.body["id"].as_i64().unwrap();
    assert_eq!(
        t.call("DELETE", &format!("/api/option-files/{id}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    let r = t
        .call("GET", &format!("/api/profiles/{p}/selection"), None, Some(&c))
        .await;
    let icon = &state(&r.body, "Custom icon")["options"][0];
    assert_eq!(
        (icon["value"].clone(), icon["changed"].clone(), icon["warning"].clone()),
        (Value::Null, json!(false), Value::Null)
    );
    assert_eq!(r.body["files"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn requires_login() {
    let t = spawn().await;
    t.setup().await;
    for (m, u) in [
        ("GET", "/api/apps"),
        ("GET", "/api/apps/available"),
        ("GET", "/api/profiles/1/selection"),
    ] {
        assert_eq!(t.call(m, u, None, None).await.status, StatusCode::UNAUTHORIZED, "{u}");
    }
}
