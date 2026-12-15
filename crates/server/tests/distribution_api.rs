//! Version codes of rebuilds, the F-Droid repo and the Obtainium feed.

mod common;

use axum::http::StatusCode;
use common::{TestApp, YOUTUBE, apk, spawn, version_code, yt_patch};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Logged-in app with a pinned official bundle, YouTube added and 20.1.0
/// uploaded.
async fn ready() -> (TestApp, String, i64, i64) {
    let t = spawn().await;
    let c = t.setup().await;
    t.official_bundle(&c, "v1", json!([yt_patch("Hide ads", true, json!([]))]))
        .await;
    let r = t
        .call("POST", "/api/apps", Some(json!({"package_name": YOUTUBE})), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let app = r.body["id"].as_i64().unwrap();
    let profile = r.body["profiles"][0]["id"].as_i64().unwrap();
    assert_eq!(r.body["profiles"][0]["publish"], true, "the first profile is published");
    let up = t
        .upload(&format!("/api/apps/{app}/apks"), "yt.apk", &apk(YOUTUBE, "20.1.0"), &c)
        .await;
    assert_eq!(up.status, StatusCode::OK, "{:?}", up.body);
    (t, c, app, profile)
}

async fn build(t: &TestApp, c: &str, profile: i64) -> Value {
    let r = t
        .call("POST", &format!("/api/profiles/{profile}/build"), None, Some(c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let b = t.wait_build(r.body["id"].as_i64().unwrap(), c).await;
    assert_eq!(b["status"], "succeeded", "{b:?}");
    b
}

/// A public JSON file and its raw bytes.
async fn public_json(t: &TestApp, path: &str) -> (Value, Vec<u8>) {
    let (status, _, bytes) = t.get_raw(path).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    (serde_json::from_slice(&bytes).unwrap(), bytes)
}

const BASE: i64 = 20_001_000;

#[tokio::test]
async fn rebuilds_of_a_version_raise_its_version_code() {
    let (t, c, _, profile) = ready().await;
    let codes: Vec<i64> = [
        build(&t, &c, profile).await,
        build(&t, &c, profile).await,
        build(&t, &c, profile).await,
    ]
    .iter()
    .map(|b| b["version_code"].as_i64().unwrap())
    .collect();
    assert_eq!(BASE, version_code("20.1.0"));
    assert_eq!(codes, [BASE, BASE + 1, BASE + 2]);
}

#[tokio::test]
async fn the_repo_lists_the_last_three_builds() {
    let (t, c, _, profile) = ready().await;
    let mut builds = Vec::new();
    for _ in 0..4 {
        builds.push(build(&t, &c, profile).await);
    }

    let (v1, _) = public_json(&t, "/repo/index-v1.json").await;
    assert_eq!(v1["repo"]["address"], "http://localhost/repo");
    assert_eq!(v1["repo"]["name"], "SuperMorph");
    let versions = v1["packages"][YOUTUBE].as_array().unwrap();
    let codes: Vec<i64> = versions.iter().map(|v| v["versionCode"].as_i64().unwrap()).collect();
    assert_eq!(codes, [BASE + 3, BASE + 2, BASE + 1]);
    assert_eq!(v1["apps"][0]["packageName"], YOUTUBE);
    assert_eq!(v1["apps"][0]["suggestedVersionCode"], (BASE + 3).to_string());
    assert_eq!(versions[0]["hash"], builds[3]["sha256"]);
    assert_eq!(versions[0]["apkName"], format!("{YOUTUBE}_{}.apk", BASE + 3));
    assert_eq!(versions[0]["versionName"], "20.1.0");

    let (v2, v2_bytes) = public_json(&t, "/repo/index-v2.json").await;
    let sha = builds[3]["sha256"].as_str().unwrap();
    let newest = &v2["packages"][YOUTUBE]["versions"][sha];
    assert_eq!(newest["manifest"]["versionCode"], BASE + 3);
    assert_eq!(newest["file"]["name"], format!("/{YOUTUBE}_{}.apk", BASE + 3));
    assert_eq!(v2["packages"][YOUTUBE]["versions"].as_object().unwrap().len(), 3);

    let (entry, _) = public_json(&t, "/repo/entry.json").await;
    assert_eq!(entry["index"]["sha256"], hex::encode(Sha256::digest(&v2_bytes)));
    assert_eq!(entry["index"]["numPackages"], 1);

    for jar in ["/repo/index-v1.jar", "/repo/entry.jar"] {
        let (status, headers, bytes) = t.get_raw(jar).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], "application/java-archive");
        assert!(bytes.starts_with(b"signed:"), "{jar}");
    }
    // Made once while nothing changes.
    assert_eq!(*t.tool.jars.lock().unwrap(), ["index-v1.json", "entry.json"]);

    let (status, _, bytes) = t.get_raw(&format!("/repo/{YOUTUBE}_{}.apk", BASE + 3)).await;
    assert_eq!(status, StatusCode::OK);
    let mut expected = apk(YOUTUBE, "20.1.0");
    expected.extend_from_slice(format!("+patched+code{}", BASE + 3).as_bytes());
    assert_eq!(bytes, expected);
    // The oldest build is no longer listed.
    assert_eq!(
        t.get_raw(&format!("/repo/{YOUTUBE}_{BASE}.apk")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(t.get_raw("/repo/other.json").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_the_published_profile_is_in_the_repo() {
    let (t, c, app, first) = ready().await;
    let r = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Minimal"})),
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["publish"], false);
    let second = r.body["id"].as_i64().unwrap();
    let a = build(&t, &c, first).await;
    let b = build(&t, &c, second).await;

    let sha_of = |v1: &Value| v1["packages"][YOUTUBE][0]["hash"].clone();
    let (v1, _) = public_json(&t, "/repo/index-v1.json").await;
    assert_eq!(sha_of(&v1), a["sha256"]);
    assert_eq!(v1["packages"][YOUTUBE].as_array().unwrap().len(), 1);

    let r = t
        .call(
            "PATCH",
            &format!("/api/profiles/{second}"),
            Some(json!({"publish": true})),
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let p = t.call("GET", &format!("/api/profiles/{first}"), None, Some(&c)).await;
    assert_eq!(p.body["publish"], false, "one published profile per app");
    let (v1, _) = public_json(&t, "/repo/index-v1.json").await;
    assert_eq!(sha_of(&v1), b["sha256"]);
    assert_eq!(
        v1["apps"][0]["summary"],
        "YouTube patched with Morphe (Minimal profile)"
    );

    // Unpublished: the package leaves the repo.
    t.call(
        "PATCH",
        &format!("/api/profiles/{second}"),
        Some(json!({"publish": false})),
        Some(&c),
    )
    .await;
    let (v1, _) = public_json(&t, "/repo/index-v1.json").await;
    assert_eq!(v1["apps"], json!([]));
}

#[tokio::test]
async fn phones_can_add_the_repo_and_obtainium_follows_it() {
    let (t, c, _, profile) = ready().await;
    build(&t, &c, profile).await;

    let info = t.call("GET", "/api/public/repo", None, None).await;
    assert_eq!(info.status, StatusCode::OK, "{:?}", info.body);
    let fingerprint = info.body["fingerprint"].as_str().unwrap();
    assert_eq!(fingerprint.len(), 64);
    assert_eq!(fingerprint, fingerprint.to_ascii_uppercase());
    assert_eq!(
        info.body["share_url"],
        format!("http://localhost/repo?fingerprint={fingerprint}")
    );
    assert_eq!(
        info.body["fdroid_link"],
        format!("fdroidrepo://localhost/repo?fingerprint={fingerprint}")
    );
    assert_eq!(info.body["obtainium_url"], "http://localhost/obtainium.json");
    assert_eq!(info.body["apps"][0]["package_name"], YOUTUBE);
    assert_eq!(info.body["apps"][0]["version_code"], BASE);
    let link = info.body["apps"][0]["obtainium_link"].as_str().unwrap();
    assert!(link.starts_with("obtainium://app?url=%7B"), "{link}");

    let keys = t.call("GET", "/api/keystore", None, Some(&c)).await;
    assert_eq!(
        keys.body["fdroid"]["certificate_sha256"].as_str().unwrap(),
        fingerprint.to_ascii_lowercase()
    );
    assert_ne!(
        keys.body["fdroid"]["certificate_sha256"],
        keys.body["apk"]["certificate_sha256"]
    );

    let (feed, _) = public_json(&t, "/obtainium.json").await;
    let app = &feed["apps"][0];
    assert_eq!(app["id"], YOUTUBE);
    assert_eq!(app["url"], format!("http://localhost/repo?appId={YOUTUBE}"));
    assert_eq!(app["overrideSource"], "FDroidRepo");
    assert_eq!(app["latestVersion"], BASE.to_string());
    let settings: Value = serde_json::from_str(app["additionalSettings"].as_str().unwrap()).unwrap();
    assert_eq!(settings["useVersionCodeAsOSVersion"], true);
    assert_eq!(settings["appIdOrName"], YOUTUBE);
}

#[tokio::test]
async fn the_repo_name_is_a_setting() {
    let (t, c, _, _) = ready().await;
    let body = json!({"name": "  Home apps ", "description": "Ours."});
    let r = t.call("PUT", "/api/settings/repo", Some(body.clone()), None).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = t.call("PUT", "/api/settings/repo", Some(body), Some(&c)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["name"], "Home apps");
    let r = t
        .call(
            "PUT",
            "/api/settings/repo",
            Some(json!({"name": "", "description": ""})),
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    let s = t.call("GET", "/api/settings", None, Some(&c)).await;
    assert_eq!(s.body["repo"]["name"], "Home apps");
    let (v1, _) = public_json(&t, "/repo/index-v1.json").await;
    assert_eq!(v1["repo"]["name"], "Home apps");
    assert_eq!(v1["repo"]["description"], "Ours.");
}

#[tokio::test]
async fn version_codes_never_go_down_for_an_app() {
    let (t, c, app, first) = ready().await;
    build(&t, &c, first).await;
    build(&t, &c, first).await;
    // Another profile continues the numbering, so switching the published
    // profile is still an update on phones.
    let r = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Minimal"})),
            Some(&c),
        )
        .await;
    let second = r.body["id"].as_i64().unwrap();
    assert_eq!(build(&t, &c, second).await["version_code"], BASE + 2);

    // A next release whose own code is lower than the rebuilds reached.
    let up = t
        .upload(
            &format!("/api/apps/{app}/apks"),
            "next.apk",
            &apk(YOUTUBE, "20.1.1"),
            &c,
        )
        .await;
    assert_eq!(up.status, StatusCode::OK, "{:?}", up.body);
    let r = t
        .call(
            "PATCH",
            &format!("/api/profiles/{first}"),
            Some(json!({"version_mode": "pinned", "pinned_version": "20.1.1", "allow_force": true})),
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let b = build(&t, &c, first).await;
    assert_eq!(b["app_version"], "20.1.1");
    assert_eq!(b["version_code"], BASE + 3);

    // A release with a higher code of its own keeps it.
    t.upload(&format!("/api/apps/{app}/apks"), "big.apk", &apk(YOUTUBE, "20.2.0"), &c)
        .await;
    t.call(
        "PATCH",
        &format!("/api/profiles/{first}"),
        Some(json!({"pinned_version": "20.2.0"})),
        Some(&c),
    )
    .await;
    assert_eq!(build(&t, &c, first).await["version_code"], version_code("20.2.0"));
}

#[tokio::test]
async fn deleting_the_published_profile_publishes_another() {
    let (t, c, app, first) = ready().await;
    let r = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Minimal"})),
            Some(&c),
        )
        .await;
    let second = r.body["id"].as_i64().unwrap();
    let r = t
        .call("DELETE", &format!("/api/profiles/{first}"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let p = t.call("GET", &format!("/api/profiles/{second}"), None, Some(&c)).await;
    assert_eq!(p.body["publish"], true);
}

#[tokio::test]
async fn the_index_follows_renames_and_bounds_signing_per_host() {
    let (t, c, app, profile) = ready().await;
    build(&t, &c, profile).await;
    let (v1, _) = public_json(&t, "/repo/index-v1.json").await;
    assert_eq!(v1["apps"][0]["name"], "YouTube");
    t.call(
        "PATCH",
        &format!("/api/apps/{app}"),
        Some(json!({"name": "YouTube Plus"})),
        Some(&c),
    )
    .await;
    let (v1, _) = public_json(&t, "/repo/index-v1.json").await;
    assert_eq!(v1["apps"][0]["name"], "YouTube Plus");
    let signed = t.tool.jars.lock().unwrap().len();
    assert_eq!(signed, 4, "made again after the rename");

    // A full cache must never serve a different host’s signed index.
    for i in 0..10 {
        let (status, _, bytes) = t.get_raw_host("/repo/index-v1.json", &format!("host{i}.lan")).await;
        if i < 3 {
            assert_eq!(status, StatusCode::OK);
            let v1: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(v1["repo"]["address"], format!("http://host{i}.lan/repo"));
        } else {
            assert_eq!(status, StatusCode::BAD_REQUEST);
        }
    }
    assert_eq!(t.tool.jars.lock().unwrap().len(), signed + 2 * 3);
}
