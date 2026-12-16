//! APK uploads, the build queue and public downloads.

mod common;

use std::io::Write;

use axum::http::StatusCode;
use common::{TestApp, YOUTUBE, apk, option, spawn, yt_patch};
use serde_json::{Value, json};

/// Logged-in app with a pinned official bundle, YouTube added and its
/// recommended version (20.1.0) uploaded.
async fn ready(patches: Value) -> (TestApp, String, i64, i64) {
    let t = spawn().await;
    let c = t.setup().await;
    t.official_bundle(&c, "v1", patches).await;
    let r = t
        .call("POST", "/api/apps", Some(json!({"package_name": YOUTUBE})), Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let app = r.body["id"].as_i64().unwrap();
    let profile = r.body["profiles"][0]["id"].as_i64().unwrap();
    let up = t
        .upload(&format!("/api/apps/{app}/apks"), "yt.apk", &apk(YOUTUBE, "20.1.0"), &c)
        .await;
    assert_eq!(up.status, StatusCode::OK, "{:?}", up.body);
    (t, c, app, profile)
}

async fn build(t: &TestApp, c: &str, profile: i64, body: Option<Value>) -> Value {
    let r = t
        .call("POST", &format!("/api/profiles/{profile}/build"), body, Some(c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    t.wait_build(r.body["id"].as_i64().unwrap(), c).await
}

fn patches() -> Value {
    json!([
        yt_patch("Hide ads", true, json!([option("mode", "String", json!("all"), None)])),
        yt_patch("Theme", false, json!([])),
    ])
}

#[tokio::test]
async fn uploads_must_be_the_apps_package() {
    let (t, c, app, _) = ready(patches()).await;
    let path = format!("/api/apps/{app}/apks");

    let r = t.upload(&path, "other.apk", &apk("com.example.other", "1.0"), &c).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert!(
        r.body["error"].as_str().unwrap().contains("com.example.other"),
        "{:?}",
        r.body
    );
    let r = t.upload(&path, "notes.txt", b"hello", &c).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t.upload(&path, "broken.apk", b"not json", &c).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t.upload(&path, "again.apk", &apk(YOUTUBE, "20.1.0"), &c).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "the same file twice");

    let r = t.upload(&path, "newer.apkm", &apk(YOUTUBE, "20.2.0"), &c).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let list = t.call("GET", &path, None, Some(&c)).await;
    let versions: Vec<&str> = list
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["version"].as_str().unwrap())
        .collect();
    assert_eq!(versions, ["20.2.0", "20.1.0"], "newest first");
    assert_eq!(list.body[1]["architectures"], json!(["arm64-v8a", "x86"]));

    let id = list.body[0]["id"].as_i64().unwrap();
    assert_eq!(
        t.call("DELETE", &format!("/api/apks/{id}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        t.call("GET", &path, None, Some(&c))
            .await
            .body
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn app_cards_use_last_success_and_compare_patch_releases() {
    let (t, c, _, p) = ready(patches()).await;
    let apps = || t.call("GET", "/api/apps", None, Some(&c));
    assert_eq!(apps().await.body[0]["last_patches"], Value::Null);
    assert_eq!(build(&t, &c, p, None).await["status"], "succeeded");
    let first = apps().await.body;
    let patch = &first[0]["last_patches"][0];
    assert_eq!(patch["version"], "v1");
    assert_eq!(patch["checked"], true);
    assert_eq!(patch["update_tag"], Value::Null);
    sqlx::query(
        "INSERT INTO build(profile_id, trigger, status, queued_at, finished_at)
                 VALUES (?, 'manual', 'failed', unixepoch(), unixepoch())",
    )
    .bind(p)
    .execute(&t.state.db)
    .await
    .unwrap();
    t.official_bundle(&c, "v2", patches()).await;
    let updated = apps().await.body;
    assert_eq!(updated[0]["last_patches"][0]["version"], "v1");
    assert_eq!(updated[0]["last_patches"][0]["update_tag"], "v2");
    sqlx::query("UPDATE patch_source SET latest_tag = 'v10' WHERE id = 1")
        .execute(&t.state.db)
        .await
        .unwrap();
    assert_eq!(apps().await.body[0]["last_patches"][0]["update_tag"], "v10");
}

#[tokio::test]
async fn builds_the_target_version_and_serves_it() {
    let (t, c, _, p) = ready(patches()).await;
    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": ["Hide ads"],
        "options": {"Hide ads": {"mode": "some"}}}]});
    assert_eq!(
        t.call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        t.call("GET", "/api/keystore", None, Some(&c)).await.body["apk"],
        Value::Null
    );

    let b = build(&t, &c, p, None).await;
    assert_eq!(b["status"], "succeeded", "{b:?}");
    assert_eq!(b["app_version"], "20.1.0");
    assert_eq!(b["tool_version"], "9.9.9");
    assert_eq!(b["trigger"], "manual");
    assert_eq!(b["report"]["applied_patches"], json!(["Hide ads"]));
    assert_eq!(b["plan"]["patches"][0]["options"], json!({"mode": "some"}));
    assert_eq!(b["plan"]["bundles"][0]["version"], "v1");
    let name = b["artifact_name"].as_str().unwrap().to_string();
    assert_eq!(name, "YouTube-20.1.0-Default.apk");

    {
        let runs = t.tool.runs.lock().unwrap();
        let run = &runs[0];
        assert_eq!(
            run.options[0]["patches"],
            json!({"Hide ads": {"enabled": true, "options": {"mode": "some"}}, "Theme": {"enabled": false, "options": {}}})
        );
        assert_eq!(run.keep_abis, None, "all ABIs are kept by default");
        assert!(!run.force);
        assert_eq!(run.bundles, 1);
    }
    let ks = t.call("GET", "/api/keystore", None, Some(&c)).await;
    assert_eq!(ks.body["apk"]["alias"], "SuperMorph");

    let log = t
        .call("GET", &format!("/api/builds/{}/log", b["id"]), None, Some(&c))
        .await;
    let log: Vec<&str> = log
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    assert!(log.contains(&"INFO: patching"), "{log:?}");
    // Steps, in order, each a marker with its start time.
    let phases: Vec<&str> = log
        .iter()
        .filter_map(|l| l.strip_prefix("::phase::"))
        .map(|l| l.split_once(' ').unwrap().1)
        .collect();
    assert_eq!(
        phases,
        [
            "Set up",
            "Get the APK",
            "Choose patches",
            "Prepare",
            "Patch",
            "Sign",
            "Publish"
        ]
    );

    // Public, without a session.
    let d = t.call("GET", "/api/public/downloads", None, None).await;
    assert_eq!(d.status, StatusCode::OK);
    assert_eq!(d.body[0]["file_name"], name);
    let url = d.body[0]["url"].as_str().unwrap().to_string();
    let (status, headers, bytes) = t.get_raw(&url).await;
    assert_eq!(status, StatusCode::OK);
    let mut expected = apk(YOUTUBE, "20.1.0");
    expected.extend_from_slice(b"+patched");
    assert_eq!(bytes, expected);
    assert_eq!(headers["content-type"], "application/vnd.android.package-archive");
    assert_eq!(d.body[0]["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(
        t.get_raw(&format!("/dl/{}/other.apk", b["id"])).await.0,
        StatusCode::NOT_FOUND
    );

    // A rebuild signs with the same keystore.
    let r = t
        .call("POST", &format!("/api/builds/{}/rebuild", b["id"]), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let again = t.wait_build(r.body["id"].as_i64().unwrap(), &c).await;
    assert_eq!(again["status"], "succeeded");
    assert_eq!(again["trigger"], "rebuild");
    {
        let finishes = t.tool.finishes.lock().unwrap();
        assert_eq!(finishes[0].keystore, finishes[1].keystore);
        assert_eq!(finishes[0].password.len(), 48, "random password");
        // A rebuild of the same version gets a higher version code.
        assert_eq!(finishes[0].version_code, None);
        assert!(finishes[1].version_code.is_some());
    }

    let list = t
        .call("GET", &format!("/api/builds?profile_id={p}"), None, Some(&c))
        .await;
    assert_eq!(list.body.as_array().unwrap().len(), 2);
    assert_eq!(list.body[0]["id"], again["id"], "newest first");
    let d = t.call("GET", "/api/public/downloads", None, None).await;
    assert_eq!(d.body.as_array().unwrap().len(), 1, "only the latest build per profile");
    assert_eq!(d.body[0]["build_id"], again["id"]);

    // Older builds are no longer public, but the admin can still fetch them.
    assert_eq!(t.get_raw(&url).await.0, StatusCode::NOT_FOUND);
    let admin_url = format!("/api/builds/{}/apk", b["id"]);
    assert_eq!(t.get_raw(&admin_url).await.0, StatusCode::UNAUTHORIZED);
    let (status, _, bytes) = t.get_raw_as(&admin_url, &c).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, expected);
    assert_eq!(again["plan"]["apk_name"], "yt.apk");

    // A disabled profile is not public.
    let off = json!({"enabled": false});
    t.call("PATCH", &format!("/api/profiles/{p}"), Some(off), Some(&c))
        .await;
    assert_eq!(t.call("GET", "/api/public/downloads", None, None).await.body, json!([]));
}

#[tokio::test]
async fn experimental_versions_need_the_profile_setting() {
    // yt_patch lists 20.2.0 as experimental.
    let (t, c, app, p) = ready(patches()).await;
    let up = t
        .upload(&format!("/api/apps/{app}/apks"), "new.apk", &apk(YOUTUBE, "20.2.0"), &c)
        .await;
    let req = json!({"apk_file_id": up.body["id"]});
    let b = build(&t, &c, p, Some(req.clone())).await;
    assert_eq!(b["status"], "failed");
    assert_eq!(b["plan"], Value::Null);
    let log = t
        .call("GET", &format!("/api/builds/{}/log", b["id"]), None, Some(&c))
        .await;
    assert!(log.body.to_string().contains("experimental"), "{:?}", log.body);

    let allow = json!({"allow_experimental": true});
    assert_eq!(
        t.call("PATCH", &format!("/api/profiles/{p}"), Some(allow), Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    let b = build(&t, &c, p, Some(req)).await;
    assert_eq!(b["status"], "succeeded", "{b:?}");
    assert_eq!(b["report"]["applied_patches"], json!(["Hide ads"]));
}

#[tokio::test]
async fn rebuild_needs_the_same_apk() {
    let (t, c, app, p) = ready(patches()).await;
    let b = build(&t, &c, p, None).await;
    let apks = t.call("GET", &format!("/api/apps/{app}/apks"), None, Some(&c)).await;
    let id = apks.body[0]["id"].as_i64().unwrap();
    assert_eq!(
        t.call("DELETE", &format!("/api/apks/{id}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    let r = t
        .call("POST", &format!("/api/builds/{}/rebuild", b["id"]), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.body["error"], "the APK this build used has been deleted");
}

#[tokio::test]
async fn needs_an_apk_of_the_target_version() {
    let (t, c, app, p) = ready(patches()).await;
    let pin = json!({"version_mode": "pinned", "pinned_version": "20.2.0", "allow_experimental": true});
    assert_eq!(
        t.call("PATCH", &format!("/api/profiles/{p}"), Some(pin), Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    let b = build(&t, &c, p, None).await;
    assert_eq!(b["status"], "failed");
    assert_eq!(b["error"], "no APK of version 20.2.0 has been uploaded");
    assert_eq!(b["missing_apk"], "20.2.0");

    t.upload(&format!("/api/apps/{app}/apks"), "yt.apk", &apk(YOUTUBE, "20.2.0"), &c)
        .await;
    assert_eq!(build(&t, &c, p, None).await["status"], "succeeded");
}

#[tokio::test]
async fn skips_patches_for_other_versions_unless_forced() {
    let (t, c, app, p) = ready(json!([
        yt_patch("Hide ads", true, json!([])),
        {"name": "Anywhere", "description": null, "default": true, "category": null,
         "compatiblePackages": null, "dependencies": [], "options": []}
    ]))
    .await;
    let up = t
        .upload(&format!("/api/apps/{app}/apks"), "old.apk", &apk(YOUTUBE, "19.0.0"), &c)
        .await;
    let old = json!({"apk_file_id": up.body["id"]});

    let b = build(&t, &c, p, Some(old.clone())).await;
    assert_eq!(b["status"], "succeeded", "{b:?}");
    assert_eq!(b["app_version"], "19.0.0");
    assert_eq!(b["plan"]["skipped"], json!(["Hide ads"]));
    assert_eq!(b["report"]["applied_patches"], json!(["Anywhere"]));

    let force = json!({"allow_force": true, "abis": ["arm64-v8a"]});
    assert_eq!(
        t.call("PATCH", &format!("/api/profiles/{p}"), Some(force), Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    let b = build(&t, &c, p, Some(old)).await;
    assert_eq!(b["status"], "succeeded", "{b:?}");
    assert_eq!(b["plan"]["skipped"], json!([]));
    let runs = t.tool.runs.lock().unwrap();
    assert!(runs[1].force);
    assert_eq!(runs[1].keep_abis, Some(vec!["arm64-v8a".to_string()]));
}

#[tokio::test]
async fn reports_failures() {
    let (t, c, app, p) = ready(patches()).await;
    let bad = json!({"packageName": YOUTUBE, "versionName": "20.1.0", "fail": "Signing failed: bad key"});
    let up = t
        .upload(
            &format!("/api/apps/{app}/apks"),
            "bad.apk",
            bad.to_string().as_bytes(),
            &c,
        )
        .await;
    let b = build(&t, &c, p, Some(json!({"apk_file_id": up.body["id"]}))).await;
    assert_eq!(b["status"], "failed");
    assert_eq!(b["error"], "Signing failed: bad key");
    assert_eq!(b["report"]["failure_reason"], "Signing failed: bad key");
    assert_eq!(b["artifact_name"], Value::Null);
    assert_eq!(t.call("GET", "/api/public/downloads", None, None).await.body, json!([]));

    // Nothing selected that applies.
    let none = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": [], "options": {}}]});
    t.call("PUT", &format!("/api/profiles/{p}/selection"), Some(none), Some(&c))
        .await;
    let b = build(&t, &c, p, None).await;
    assert_eq!(b["error"], "none of the selected patches applies to version 20.1.0");
}

#[tokio::test]
async fn required_options_must_be_set() {
    let (t, c, _, p) = ready(json!([yt_patch(
        "Rename",
        true,
        json!([{"key": "name", "title": "Name", "description": null, "required": true, "type": "String",
            "default": null, "values": null, "kind": null}])
    )]))
    .await;
    let b = build(&t, &c, p, None).await;
    assert_eq!(b["status"], "failed");
    assert_eq!(b["error"], "set the required options of: Rename");
}

#[tokio::test]
async fn cancels_queued_and_running_builds() {
    let (t, c, app, p) = ready(patches()).await;
    let hang = json!({"packageName": YOUTUBE, "versionName": "20.1.0", "hang": true});
    let up = t
        .upload(
            &format!("/api/apps/{app}/apks"),
            "hang.apk",
            hang.to_string().as_bytes(),
            &c,
        )
        .await;
    let r = t
        .call(
            "POST",
            &format!("/api/profiles/{p}/build"),
            Some(json!({"apk_file_id": up.body["id"]})),
            Some(&c),
        )
        .await;
    let id = r.body["id"].as_i64().unwrap();

    let again = t
        .call("POST", &format!("/api/profiles/{p}/build"), None, Some(&c))
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT, "one active build per profile");
    let in_use = t
        .call("DELETE", &format!("/api/apks/{}", up.body["id"]), None, Some(&c))
        .await;
    assert_eq!(in_use.status, StatusCode::CONFLICT, "the build uses the APK");

    for _ in 0..200 {
        if !t.tool.runs.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let r = t
        .call("POST", &format!("/api/builds/{id}/cancel"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let b = t.wait_build(id, &c).await;
    assert_eq!(b["status"], "cancelled");
    assert_eq!(b["error"], Value::Null);
    let r = t
        .call("POST", &format!("/api/builds/{id}/cancel"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);

    assert_eq!(
        t.call("DELETE", &format!("/api/builds/{id}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        t.call("GET", &format!("/api/builds/{id}"), None, Some(&c)).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn passes_option_files_as_local_paths() {
    let (t, c, _, p) = ready(json!([yt_patch(
        "Custom branding",
        true,
        json!([
            {"key": "icon", "title": "Icon", "description": null, "required": false, "type": "String",
             "default": null, "values": null, "kind": "Image", "allowedExtensions": ["png"]},
            {"key": "res", "title": "Resources", "description": null, "required": false, "type": "String",
             "default": null, "values": null, "kind": "Folder"}
        ])
    )]))
    .await;
    let icon = t
        .upload(&format!("/api/profiles/{p}/option-files"), "icon.png", b"PNGDATA", &c)
        .await;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("mipmap/icon.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"XMLDATA").unwrap();
    let zip = zip.finish().unwrap().into_inner();
    let folder = t
        .upload(&format!("/api/profiles/{p}/option-files"), "res.zip", &zip, &c)
        .await;
    assert_eq!(folder.status, StatusCode::OK, "{:?}", folder.body);

    let save = json!({"sources": [{"source_id": 1, "bundle_version": "v1", "selected": ["Custom branding"],
        "options": {"Custom branding": {"icon": icon.body["marker"], "res": folder.body["marker"]}}}]});
    assert_eq!(
        t.call("PUT", &format!("/api/profiles/{p}/selection"), Some(save), Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    let b = build(&t, &c, p, None).await;
    assert_eq!(b["status"], "succeeded", "{b:?}");
    assert_eq!(
        b["plan"]["patches"][0]["options"]["icon"], icon.body["marker"],
        "the plan keeps markers"
    );

    let runs = t.tool.runs.lock().unwrap();
    let opts = &runs[0].options[0]["patches"]["Custom branding"]["options"];
    let icon_path = opts["icon"].as_str().unwrap();
    let res_path = opts["res"].as_str().unwrap();
    assert!(icon_path.ends_with("icon.png"), "{icon_path}");
    assert_eq!(runs[0].files[icon_path], b"PNGDATA");
    assert_eq!(runs[0].files[res_path], b"XMLDATA", "the zip is unpacked into a folder");
}

#[tokio::test]
async fn deleting_a_profile_removes_its_builds() {
    let (t, c, app, p) = ready(patches()).await;
    let b = build(&t, &c, p, None).await;
    let other = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Second"})),
            Some(&c),
        )
        .await;
    assert_eq!(other.status, StatusCode::OK, "{:?}", other.body);
    assert_eq!(
        t.call("DELETE", &format!("/api/profiles/{p}"), None, Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        t.call("GET", &format!("/api/builds/{}", b["id"]), None, Some(&c))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let url = format!("/dl/{}/{}", b["id"], b["artifact_name"].as_str().unwrap());
    assert_eq!(t.get_raw(&url).await.0, StatusCode::NOT_FOUND);
    let files = t.state.config.files_dir().join("builds");
    let left: Vec<_> = walk(&files);
    assert!(left.is_empty(), "{left:?}");
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .flat_map(|e| {
            if e.path().is_dir() {
                walk(&e.path())
            } else {
                vec![e.path()]
            }
        })
        .collect()
}

#[tokio::test]
async fn build_routes_need_a_session() {
    let (t, _, _, p) = ready(patches()).await;
    for (method, path) in [
        ("POST", format!("/api/profiles/{p}/build")),
        ("GET", "/api/builds".into()),
        ("GET", "/api/events".into()),
        ("GET", "/api/apps/1/apks".into()),
        ("GET", "/api/keystore".into()),
    ] {
        assert_eq!(
            t.call(method, &path, None, None).await.status,
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
    }
}

#[tokio::test]
async fn needs_the_build_the_bundle_pins() {
    // One version name, several builds: the patches want version code 7.
    let pinned = |name: &str| {
        let mut p = yt_patch(name, true, json!([]));
        p["compatiblePackages"][0]["targets"][0]["versionCodes"] = json!({"ARM64_V8A": 7});
        p
    };
    let (t, c, app, p) = ready(json!([pinned("Hide ads"), pinned("Theme")])).await;
    let b = build(&t, &c, p, None).await;
    assert_eq!(b["status"], "failed");
    assert_eq!(b["missing_apk"], "20.1.0");
    let error = b["error"].as_str().unwrap();
    assert!(error.contains("version code 20001000"), "{error}");
    assert!(error.contains("version code 7 (arm64-v8a)"), "{error}");

    assert!(
        supermorph::automation::check(&t.state)
            .await
            .unwrap()
            .builds_queued
            .is_empty()
    );
    let right = json!({"packageName": YOUTUBE, "versionName": "20.1.0", "versionCode": 7});
    let up = t
        .upload(
            &format!("/api/apps/{app}/apks"),
            "yt.apk",
            right.to_string().as_bytes(),
            &c,
        )
        .await;
    assert_eq!(up.status, StatusCode::OK, "{:?}", up.body);
    // The correct variant changes the automatic build input even with the same version name.
    let report = supermorph::automation::check(&t.state).await.unwrap();
    assert_eq!(report.builds_queued.len(), 1);
    let b = t.wait_build(report.builds_queued[0], &c).await;
    assert!(
        supermorph::automation::check(&t.state)
            .await
            .unwrap()
            .builds_queued
            .is_empty()
    );
    assert_eq!(b["status"], "succeeded", "{b}");
    assert_eq!(b["apk_file_id"], up.body["id"]);
}

#[tokio::test]
async fn deleted_profiles_never_recycle_build_ids() {
    let (t, c, a, p) = ready(patches()).await;
    let other = t
        .call(
            "POST",
            &format!("/api/apps/{a}/profiles"),
            Some(json!({"name":"Other"})),
            Some(&c),
        )
        .await;
    let second = other.body["id"].as_i64().unwrap();
    let first = build(&t, &c, p, None).await;
    assert_eq!(
        t.call("DELETE", &format!("/api/profiles/{p}"), None, Some(&c))
            .await
            .status,
        200
    );
    let next = build(&t, &c, second, None).await;
    assert!(next["id"].as_i64().unwrap() > first["id"].as_i64().unwrap());
    assert_eq!(next["profile_name"], "Other");
}

#[tokio::test]
async fn concurrent_queue_prevents_deletion_of_requested_apk() {
    let (t, c, _, p) = ready(patches()).await;
    // The queue insertion owns SQLite's write lock. Until commit, a separate
    // read on the deletion path would still see the APK as unused.
    let mut tx = t.state.db.begin().await.unwrap();
    sqlx::query("INSERT INTO build(profile_id, trigger, status, apk_file_id, queued_at) VALUES (?, 'manual', 'queued', 1, unixepoch())")
      .bind(p).execute(&mut *tx).await.unwrap();
    let commit = async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        tx.commit().await.unwrap()
    };
    let (r, ()) = tokio::join!(t.call("DELETE", "/api/apks/1", None, Some(&c)), commit);
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(
        t.call("GET", "/api/builds/1", None, Some(&c)).await.body["apk_file_id"],
        1
    );
}

#[tokio::test]
async fn failed_publication_removes_uploaded_files() {
    let (t, c, _, p) = ready(patches()).await;
    sqlx::query("CREATE TRIGGER fail_publish BEFORE UPDATE OF built_apk ON build BEGIN SELECT RAISE(ABORT,'publication failed'); END")
        .execute(&t.state.db).await.unwrap();
    let b = build(&t, &c, p, None).await;
    assert_eq!(b["status"], "failed");
    assert!(b["error"].as_str().unwrap().contains("publication failed"));
    let dir = t.state.config.files_dir().join(format!("builds/{YOUTUBE}/{}", b["id"]));
    assert!(!dir.exists() || std::fs::read_dir(dir).unwrap().next().is_none());
}

#[tokio::test]
async fn disabled_source_is_ignored_until_reenabled() {
    let (t, c, _, p) = ready(patches()).await;
    assert_eq!(
        t.call("PATCH", "/api/sources/1", Some(json!({"enabled":false})), Some(&c))
            .await
            .status,
        200
    );
    assert!(
        supermorph::automation::check(&t.state)
            .await
            .unwrap()
            .builds_queued
            .is_empty()
    );
    assert_eq!(build(&t, &c, p, None).await["status"], "failed");
    assert!(t.tool.runs.lock().unwrap().is_empty());
    assert_eq!(
        t.call("PATCH", "/api/sources/1", Some(json!({"enabled":true})), Some(&c))
            .await
            .status,
        200
    );
    assert_eq!(build(&t, &c, p, None).await["status"], "succeeded");
}

#[tokio::test]
async fn new_bundle_with_same_manifest_version_rebuilds_and_rejects_old_draft() {
    let (t, c, _, p) = ready(patches()).await;
    let path = format!("/api/profiles/{p}/selection");
    let old = t.call("GET", &path, None, Some(&c)).await.body;
    assert_eq!(build(&t, &c, p, None).await["status"], "succeeded");
    let next = json!([yt_patch("Hide ads", true, json!([])), yt_patch("New", true, json!([]))]);
    t.github.publish(
        common::OFFICIAL_REPO,
        "v2",
        false,
        "p.mpp",
        common::bundle_with("v1", Some(common::OFFICIAL_SIGNER), next),
    );
    let report = supermorph::automation::check(&t.state).await.unwrap();
    assert_eq!(report.sources_updated.len(), 1);
    assert_eq!(report.builds_queued.len(), 1);
    let b = t.wait_build(report.builds_queued[0], &c).await;
    assert_eq!(b["plan"]["patches"].as_array().unwrap().len(), 2);
    let stale = json!({"sources":[{"source_id":1,"bundle_version":"v1","bundle_sha256":old["sources"][0]["bundle_sha256"],"selected":["Hide ads"],"options":{}}]});
    let mut legacy = stale.clone();
    legacy["sources"][0].as_object_mut().unwrap().remove("bundle_sha256");
    assert_eq!(t.call("PUT", &path, Some(stale), Some(&c)).await.status, 409);
    assert_eq!(t.call("PUT", &path, Some(legacy), Some(&c)).await.status, 409);
}

#[tokio::test]
async fn ambiguous_patch_names_fail_before_running_the_cli() {
    let (t, c, _, p) = ready(patches()).await;
    t.github.publish(
        "extra/patches",
        "v1",
        false,
        "p.mpp",
        common::bundle_with("v1", None, json!([yt_patch("Hide ads", false, json!([]))])),
    );
    let s = t
        .call("POST", "/api/sources", Some(json!({"repo":"extra/patches"})), Some(&c))
        .await;
    let id = s.body["id"].as_i64().unwrap();
    assert_eq!(
        t.call("POST", &format!("/api/sources/{id}/refresh"), None, Some(&c))
            .await
            .status,
        200
    );
    assert_eq!(
        t.call(
            "PATCH",
            &format!("/api/profiles/{p}"),
            Some(json!({"source_ids":[1,id]})),
            Some(&c)
        )
        .await
        .status,
        200
    );
    let b = build(&t, &c, p, None).await;
    assert_eq!(b["status"], "failed");
    assert!(b["error"].as_str().unwrap().contains("Hide ads"));
    assert!(t.tool.runs.lock().unwrap().is_empty());
}

/// Run after building web/ and installing a Playwright Chromium browser.
/// Set BROWSER_EXECUTABLE to use an existing Chrome or Edge installation.
#[tokio::test]
#[ignore = "requires the built web UI, Node and a browser"]
async fn browser_regressions() {
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
    for width in [1366, 390] {
        let (t, c, _, p) = ready(patches()).await;
        let selection = json!({"sources":[{"source_id":1,"bundle_version":"v1","selected":["Hide ads"],"options":{}}]});
        assert_eq!(
            t.call("PUT", "/api/profiles/1/selection", Some(selection), Some(&c))
                .await
                .status,
            200
        );
        let mut next = patches();
        let mut level = option("Level", "Int", json!(2), Some("IntSlider"));
        level["min"] = json!(0);
        level["max"] = json!(10);
        level["step"] = json!(1);
        level["values"] = json!([{"label": "High", "value": 8}]);
        let mut wildcard = yt_patch("Wildcard", true, json!([level]));
        wildcard["compatiblePackages"][0]["targets"][0]["version"] = Value::Null;
        next.as_array_mut().unwrap().push(wildcard);
        t.official_bundle(&c, "v2", next).await;
        let first = build(&t, &c, p, None).await;
        assert_eq!(first["plan"]["patches"].as_array().unwrap().len(), 2);
        sqlx::query("UPDATE patch_source SET latest_tag = 'v3' WHERE id = 1")
            .execute(&t.state.db)
            .await
            .unwrap();
        let password = format!("{:032x}", rand::random::<u128>());
        supermorph::auth::reset_admin(&t.state.db, Some("tester"), &password)
            .await
            .unwrap();
        let mut state = t.state.clone();
        std::sync::Arc::make_mut(&mut state.config).web_dir = web.join("build");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, supermorph::app::router(state)).await.unwrap() });
        let status = tokio::process::Command::new("node")
            .current_dir(&web)
            .arg("tests/ui.mjs")
            .arg(format!("http://{addr}"))
            .arg(width.to_string())
            .env("UI_TEST_PASSWORD", password)
            .kill_on_drop(true)
            .status()
            .await
            .unwrap();
        server.abort();
        assert!(status.success(), "UI regression at {width}px");
    }
}
