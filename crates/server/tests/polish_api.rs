//! Encrypted secrets, build settings, pruning, keystore upload and export,
//! backups, morphe-desktop updates and app icons.

mod common;

use axum::http::StatusCode;
use common::{TestApp, YOUTUBE, apk, spawn, yt_patch};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use supermorph::morphe::DESKTOP_REPO;

/// Logged-in app with a pinned official bundle, YouTube added and 20.1.0
/// uploaded.
async fn ready() -> (TestApp, String, i64, i64) {
    let t = spawn().await;
    let c = t.setup().await;
    ready_on(&t, &c).await;
    let r = t.call("GET", "/api/apps", None, Some(&c)).await;
    let app = &r.body[0];
    let (a, p) = (app["id"].as_i64().unwrap(), app["profiles"][0]["id"].as_i64().unwrap());
    (t, c, a, p)
}

async fn ready_on(t: &TestApp, c: &str) {
    t.official_bundle(c, "v1", json!([yt_patch("Hide ads", true, json!([]))]))
        .await;
    let r = t
        .call("POST", "/api/apps", Some(json!({"package_name": YOUTUBE})), Some(c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let app = r.body["id"].as_i64().unwrap();
    let up = t
        .upload(&format!("/api/apps/{app}/apks"), "yt.apk", &apk(YOUTUBE, "20.1.0"), c)
        .await;
    assert_eq!(up.status, StatusCode::OK, "{:?}", up.body);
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

async fn sign_in_to_play(t: &TestApp, c: &str) {
    let r = t
        .call(
            "PUT",
            "/api/settings/play",
            Some(json!({"email": "x@example.com", "oauth_token": "oauth2_4/good"})),
            Some(c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
}

#[tokio::test]
async fn secrets_are_stored_encrypted() {
    let (t, c, _, profile) = ready().await;
    sign_in_to_play(&t, &c).await;
    build(&t, &c, profile).await;

    let password: String = sqlx::query_scalar("SELECT password FROM keystore WHERE purpose = 'apk'")
        .fetch_one(&t.state.db)
        .await
        .unwrap();
    assert!(password.starts_with("enc1:"), "{password}");
    let finish = t.tool.finishes.lock().unwrap()[0].clone();
    assert!(!finish.password.starts_with("enc1:"), "builds get the plain password");
    assert_eq!(t.state.secrets.decrypt(&password).unwrap(), finish.password);

    let play: String = sqlx::query_scalar("SELECT value FROM setting WHERE key = 'play'")
        .fetch_one(&t.state.db)
        .await
        .unwrap();
    assert!(!play.contains("aas-token"), "{play}");
    // The stores get the decrypted token (the fake checks it).
    let account = supermorph::settings::play_account(&t.state.db, &t.state.secrets)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(account.aas_token, "aas-token");
}

#[tokio::test]
async fn plain_secrets_from_before_are_encrypted_at_start() {
    let t = spawn().await;
    sqlx::query(
        "INSERT INTO keystore (purpose, file_key, alias, password, certificate_sha256, created_at)
         VALUES ('apk', 'k', 'a', 'plain-pw', 'abc', 0)",
    )
    .execute(&t.state.db)
    .await
    .unwrap();
    supermorph::secrets::encrypt_stored(&t.state.db, &t.state.secrets)
        .await
        .unwrap();
    let password: String = sqlx::query_scalar("SELECT password FROM keystore")
        .fetch_one(&t.state.db)
        .await
        .unwrap();
    assert_eq!(t.state.secrets.decrypt(&password).unwrap(), "plain-pw");
    // Running it again leaves it alone.
    supermorph::secrets::encrypt_stored(&t.state.db, &t.state.secrets)
        .await
        .unwrap();
    let again: String = sqlx::query_scalar("SELECT password FROM keystore")
        .fetch_one(&t.state.db)
        .await
        .unwrap();
    assert_eq!(again, password);
}

#[tokio::test]
async fn build_settings_apply_to_runs() {
    let (t, c, _, profile) = ready().await;
    let s = t.call("GET", "/api/settings", None, Some(&c)).await;
    assert_eq!(
        s.body["builds"],
        json!({"java_memory": "1g", "timeout_minutes": 1, "keep_builds": 5})
    );
    let put = |body: Value| t.call("PUT", "/api/settings/builds", Some(body), Some(&c));
    for bad in [
        json!({"java_memory": "lots", "timeout_minutes": 30, "keep_builds": 5}),
        json!({"java_memory": "100m", "timeout_minutes": 30, "keep_builds": 5}),
        json!({"java_memory": "2g", "timeout_minutes": 0, "keep_builds": 5}),
    ] {
        assert_eq!(put(bad.clone()).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let r = put(json!({"java_memory": "1536M", "timeout_minutes": 45, "keep_builds": 0})).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["builds"]["java_memory"], "1536m");
    build(&t, &c, profile).await;
    let run = t.tool.runs.lock().unwrap()[0].clone();
    assert_eq!((run.memory.as_str(), run.timeout_secs), ("1536m", 45 * 60));
}

async fn build_ids(t: &TestApp, c: &str) -> Vec<i64> {
    let r = t.call("GET", "/api/builds", None, Some(c)).await;
    r.body
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn old_builds_are_pruned_but_the_repos_stay() {
    let (t, c, app, first) = ready().await;
    t.call(
        "PUT",
        "/api/settings/builds",
        Some(json!({"java_memory": "1g", "timeout_minutes": 5, "keep_builds": 1})),
        Some(&c),
    )
    .await;
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(build(&t, &c, first).await["id"].as_i64().unwrap());
    }
    // Pruning runs after each build; wait for the last one's.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    // Published: the repo's last three stay.
    assert_eq!(build_ids(&t, &c).await, vec![ids[4], ids[3], ids[2]]);

    // Another profile published: the first keeps only its newest.
    let r = t
        .call(
            "POST",
            &format!("/api/apps/{app}/profiles"),
            Some(json!({"name": "Minimal"})),
            Some(&c),
        )
        .await;
    let second = r.body["id"].as_i64().unwrap();
    t.call(
        "PATCH",
        &format!("/api/profiles/{second}"),
        Some(json!({"publish": true})),
        Some(&c),
    )
    .await;
    let other = build(&t, &c, second).await["id"].as_i64().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(build_ids(&t, &c).await, vec![other, ids[4]]);
    // Uploaded APKs are never pruned.
    let apks = t.call("GET", &format!("/api/apps/{app}/apks"), None, Some(&c)).await;
    assert_eq!(apks.body.as_array().unwrap().len(), 1, "{:?}", apks.body);
}

#[tokio::test]
async fn a_keystore_can_be_uploaded_and_exported() {
    let (t, c, _, profile) = ready().await;
    build(&t, &c, profile).await;
    let path = "/api/keystore/apk";
    let mine = b"keystore:mine:storepw:keypw".as_slice();
    let (t, c) = (&t, c.as_str());
    let upload = |password: &'static str, key_password: &'static str, alias: &'static str| async move {
        t.form(
            "PUT",
            path,
            &[
                ("file", Some("my.jks"), mine),
                ("password", None, password.as_bytes()),
                ("key_password", None, key_password.as_bytes()),
                ("alias", None, alias.as_bytes()),
            ],
            Some(c),
        )
        .await
    };
    let r = upload("wrong", "keypw", "").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{:?}", r.body);
    assert!(r.body["error"].as_str().unwrap().contains("password"), "{:?}", r.body);
    assert_eq!(
        upload("storepw", "", "").await.status,
        StatusCode::BAD_REQUEST,
        "key password"
    );
    assert_eq!(
        upload("storepw", "keypw", "other").await.status,
        StatusCode::BAD_REQUEST
    );
    let r = upload("storepw", "keypw", "").await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["alias"], "mine");
    let cert = hex::encode(Sha256::digest(mine));
    assert_eq!(r.body["certificate_sha256"], cert.as_str());
    assert!(r.body["backed_up_at"].is_i64(), "an upload counts as backed up");

    let b = build(t, c, profile).await;
    assert_eq!(b["status"], "succeeded");
    let finish = t.tool.finishes.lock().unwrap().last().unwrap().clone();
    assert_eq!(finish.keystore, mine);
    assert_eq!(
        (finish.password.as_str(), finish.key_password.as_deref()),
        ("storepw", Some("keypw"))
    );

    let (status, headers, bytes) = t.get_raw_as("/api/keystore/apk/file", c).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, mine);
    assert!(
        headers[axum::http::header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("supermorph-apk.keystore")
    );
    let s = t.call("GET", "/api/keystore/apk/secret", None, Some(c)).await;
    assert_eq!(
        s.body,
        json!({"alias": "mine", "password": "storepw", "key_password": "keypw"})
    );
    assert_eq!(
        t.call("GET", "/api/keystore/nope/secret", None, Some(c)).await.status,
        StatusCode::BAD_REQUEST
    );
    let (status, ..) = t.get_raw("/api/keystore/apk/file").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "admin only");
}

#[tokio::test]
async fn a_new_repo_key_changes_the_fingerprint() {
    let (t, c, _, profile) = ready().await;
    build(&t, &c, profile).await;
    let before = t.call("GET", "/api/public/repo", None, None).await.body["fingerprint"].clone();
    let r = t
        .form(
            "PUT",
            "/api/keystore/fdroid",
            &[
                ("file", Some("ec.p12"), b"keystore:ec-key:pw"),
                ("password", None, b"pw"),
            ],
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "index signatures need RSA");
    assert!(r.body["error"].as_str().unwrap().contains("RSA"), "{:?}", r.body);
    let key = b"keystore:repo:pw".as_slice();
    let r = t
        .form(
            "PUT",
            "/api/keystore/fdroid",
            &[("file", Some("repo.p12"), key), ("password", None, b"pw")],
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let after = t.call("GET", "/api/public/repo", None, None).await.body["fingerprint"].clone();
    assert_ne!(before, after);
    assert_eq!(after, hex::encode(Sha256::digest(key)).to_ascii_uppercase());
}

#[tokio::test]
async fn a_backup_restores_on_a_new_server() {
    let (t, c, _, profile) = ready().await;
    sign_in_to_play(&t, &c).await;
    let first = build(&t, &c, profile).await;
    let cert = t.call("GET", "/api/keystore", None, Some(&c)).await.body["apk"]["certificate_sha256"].clone();

    let (status, _, _) = t.post_raw("/api/backup", json!({"passphrase": "short"}), &c).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, headers, zip) = t
        .post_raw("/api/backup", json!({"passphrase": "a long passphrase"}), &c)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[axum::http::header::CONTENT_TYPE], "application/zip");
    assert!(
        !String::from_utf8_lossy(&zip).contains("aas-token"),
        "the zip is encrypted"
    );

    let n = spawn().await;
    let (n, zip) = (&n, &zip);
    let restore = |passphrase: &'static str| async move {
        n.form(
            "POST",
            "/api/setup/restore",
            &[
                ("file", Some("backup.zip"), zip.as_slice()),
                ("passphrase", None, passphrase.as_bytes()),
            ],
            None,
        )
        .await
    };
    let r = restore("wrong passphrase").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{:?}", r.body);
    assert_eq!(r.body["error"], "wrong passphrase");
    let r = n
        .form(
            "POST",
            "/api/setup/restore",
            &[
                ("file", Some("x.zip"), b"not a zip"),
                ("passphrase", None, b"a long passphrase"),
            ],
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{:?}", r.body);

    let r = restore("a long passphrase").await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    // The backup's admin signs in; setup is done.
    let s = n.call("GET", "/api/setup/status", None, None).await;
    assert_eq!(s.body["needs_setup"], false);
    let login = n
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"username": "admin", "password": "correct horse"})),
            None,
        )
        .await;
    assert_eq!(login.status, StatusCode::OK, "{:?}", login.body);
    let nc = login.cookie.unwrap();
    assert_eq!(restore("a long passphrase").await.status, StatusCode::CONFLICT);

    let k = n.call("GET", "/api/keystore", None, Some(&nc)).await;
    assert_eq!(k.body["apk"]["certificate_sha256"], cert);
    assert!(
        k.body["apk"]["backed_up_at"].is_i64(),
        "it came from a backup: {:?}",
        k.body
    );
    let account = supermorph::settings::play_account(&n.state.db, &n.state.secrets)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(account.aas_token, "aas-token", "sealed with the new server's key");

    // History stays (without files); a new build continues the version codes.
    let downloads = n.call("GET", "/api/public/downloads", None, None).await;
    assert_eq!(downloads.body, json!([]), "no links to files the backup didn't bring");
    let builds = n.call("GET", "/api/builds", None, Some(&nc)).await;
    assert_eq!(builds.body[0]["id"], first["id"]);
    let apps = n.call("GET", "/api/apps", None, Some(&nc)).await;
    let app = apps.body[0]["id"].as_i64().unwrap();
    n.upload(&format!("/api/apps/{app}/apks"), "yt.apk", &apk(YOUTUBE, "20.1.0"), &nc)
        .await;
    let again = build(n, &nc, profile).await;
    assert_eq!(
        again["version_code"].as_i64().unwrap(),
        first["version_code"].as_i64().unwrap() + 1
    );
    let finish = n.tool.finishes.lock().unwrap()[0].clone();
    assert_eq!(finish.password, t.tool.finishes.lock().unwrap()[0].password);
}

#[tokio::test]
async fn morphe_desktop_updates_and_rolls_back() {
    let t = spawn().await;
    let c = t.setup().await;
    let jar = |v: &str| (format!("morphe-desktop-{v}-all.jar"), format!("jar {v}").into_bytes());
    let publish = |v: &str| {
        let (name, bytes) = jar(v);
        t.github.publish(DESKTOP_REPO, &format!("v{v}"), false, &name, bytes);
    };
    publish("1.0.0");
    let s = t.call("GET", "/api/tools/desktop", None, Some(&c)).await;
    assert_eq!(s.status, StatusCode::OK, "{:?}", s.body);
    assert_eq!(s.body["latest"], "1.0.0");
    assert_eq!(s.body["installed"], json!([]));

    let update = || t.call("POST", "/api/tools/desktop/update", None, Some(&c));
    let active = |body: &Value| -> Vec<(String, bool)> {
        body["installed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                (
                    v["version"].as_str().unwrap().to_string(),
                    v["active"].as_bool().unwrap(),
                )
            })
            .collect()
    };
    let r = update().await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(active(&r.body), vec![("1.0.0".into(), true)]);
    publish("2.0.0");
    let r = update().await;
    assert_eq!(active(&r.body), vec![("2.0.0".into(), true), ("1.0.0".into(), false)]);

    let activate = |v: &str| {
        t.call(
            "POST",
            "/api/tools/desktop/activate",
            Some(json!({"version": v})),
            Some(&c),
        )
    };
    let r = activate("1.0.0").await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(active(&r.body), vec![("2.0.0".into(), false), ("1.0.0".into(), true)]);
    assert_eq!(t.state.desktop.active().await.unwrap().1, "1.0.0");
    assert_eq!(activate("9.9.9").await.status, StatusCode::NOT_FOUND);

    // Only the newest three stay, and never the active one.
    for v in ["3.0.0", "4.0.0"] {
        publish(v);
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        update().await;
    }
    let r = activate("1.0.0").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "removed: {:?}", r.body);
    let s = t.call("GET", "/api/tools/desktop", None, Some(&c)).await;
    assert_eq!(
        active(&s.body),
        vec![("4.0.0".into(), true), ("3.0.0".into(), false), ("2.0.0".into(), false)]
    );
}

#[tokio::test]
async fn the_repo_shows_app_icons() {
    let (t, c, _, profile) = ready().await;
    build(&t, &c, profile).await;
    let (_, _, v2) = t.get_raw("/repo/index-v2.json").await;
    let v2: Value = serde_json::from_slice(&v2).unwrap();
    let icon = &v2["packages"][YOUTUBE]["metadata"]["icon"]["en-US"];
    let name = icon["name"].as_str().unwrap().to_string();
    assert!(name.starts_with(&format!("/icons/{YOUTUBE}.")), "{name}");
    let bytes = format!("icon:{YOUTUBE}").into_bytes();
    assert_eq!(icon["sha256"], hex::encode(Sha256::digest(&bytes)));
    let (_, _, v1) = t.get_raw("/repo/index-v1.json").await;
    let v1: Value = serde_json::from_slice(&v1).unwrap();
    assert_eq!(format!("/icons/{}", v1["apps"][0]["icon"].as_str().unwrap()), name);
    for folder in ["icons", "icons-640"] {
        let file = name.trim_start_matches("/icons/");
        let (status, headers, got) = t.get_raw(&format!("/repo/{folder}/{file}")).await;
        assert_eq!(status, StatusCode::OK, "{folder}");
        assert_eq!(headers[axum::http::header::CONTENT_TYPE], "image/png");
        assert_eq!(got, bytes);
    }
    let (status, ..) = t.get_raw("/repo/other/x.png").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let info = t.call("GET", "/api/public/repo", None, None).await;
    assert_eq!(
        format!("/icons/{}", info.body["apps"][0]["icon"].as_str().unwrap()),
        name
    );
}

#[tokio::test]
async fn version_codes_stay_above_deleted_builds() {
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
    build(&t, &c, first).await;
    let top = build(&t, &c, first).await["version_code"].as_i64().unwrap();
    let r = t
        .call("DELETE", &format!("/api/profiles/{first}"), None, Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    // Its builds are gone, but phones may have their code.
    assert_eq!(build(&t, &c, second).await["version_code"], top + 1);
}

#[tokio::test]
async fn admin_pages_get_the_app_icon_from_a_build() {
    let (t, c, app, profile) = ready().await;
    let r = t.call("GET", &format!("/api/apps/{app}"), None, Some(&c)).await;
    assert_eq!(r.body["has_icon"], false);
    let (status, ..) = t.get_raw_as(&format!("/api/apps/{app}/icon"), &c).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    build(&t, &c, profile).await;
    let r = t.call("GET", "/api/apps", None, Some(&c)).await;
    assert_eq!(r.body[0]["has_icon"], true);
    let (status, headers, got) = t.get_raw_as(&format!("/api/apps/{app}/icon"), &c).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[axum::http::header::CONTENT_TYPE], "image/png");
    assert_eq!(got, format!("icon:{YOUTUBE}").into_bytes());
    // Admin only, unlike the repo's copy.
    let (status, ..) = t.get_raw(&format!("/api/apps/{app}/icon")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn pages_are_revalidated_and_build_files_cached() {
    let t = spawn().await;
    let web = &t.state.config.web_dir;
    std::fs::create_dir_all(web.join("_app/immutable")).unwrap();
    std::fs::write(web.join("index.html"), "<html>app</html>").unwrap();
    std::fs::write(web.join("_app/immutable/0.abc.js"), "js").unwrap();

    // A client-side route falls back to the page, which is checked each time.
    let (status, headers, body) = t.get_raw("/apps/3").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"<html>app</html>");
    assert_eq!(headers["cache-control"], "no-cache");

    let (status, headers, _) = t.get_raw("/_app/immutable/0.abc.js").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["cache-control"], "public, max-age=31536000, immutable");
}

#[tokio::test]
async fn missing_signing_file_aborts_backup() {
    let (t, c, _, p) = ready().await;
    build(&t, &c, p).await;
    t.state.storage.delete("keystores/apk.keystore").await.unwrap();
    let (status, _, _) = t.post_raw("/api/backup", json!({"passphrase":"test backup"}), &c).await;
    assert!(!status.is_success());
    let keys = t.call("GET", "/api/keystore", None, Some(&c)).await;
    assert!(keys.body["apk"]["backed_up_at"].is_null());
}

#[tokio::test]
async fn restore_cleanup_failure_leaves_setup_retryable() {
    let (t, c, _, p) = ready().await;
    build(&t, &c, p).await;
    assert_eq!(t.get_raw("/api/public/repo").await.0, 200);
    let (_, _, zip) = t.post_raw("/api/backup", json!({"passphrase":"test backup"}), &c).await;
    let n = spawn().await;
    // A phone may have opened the public repo before the admin restored a backup.
    let (status, _, before) = n.get_raw("/api/public/repo").await;
    assert_eq!(status, 200);
    sqlx::query("CREATE TRIGGER fail_cleanup BEFORE UPDATE OF artifact_key ON build BEGIN SELECT RAISE(ABORT, 'cleanup failed'); END")
        .execute(&n.state.db).await.unwrap();
    let fields = [
        ("file", Some("backup.zip"), zip.as_slice()),
        ("passphrase", None, b"test backup".as_slice()),
    ];
    let first = n.form("POST", "/api/setup/restore", &fields, None).await;
    assert!(!first.status.is_success());
    assert_eq!(
        n.call("GET", "/api/setup/status", None, None).await.body["needs_setup"],
        true
    );
    let (status, _, after) = n.get_raw("/api/public/repo").await;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_slice::<Value>(&before).unwrap()["fingerprint"],
        serde_json::from_slice::<Value>(&after).unwrap()["fingerprint"]
    );
    sqlx::query("DROP TRIGGER fail_cleanup")
        .execute(&n.state.db)
        .await
        .unwrap();
    assert_eq!(n.form("POST", "/api/setup/restore", &fields, None).await.status, 200);
}

#[tokio::test]
async fn first_index_during_key_import_finishes() {
    use tokio::time::{Duration, sleep, timeout};
    let t = spawn().await;
    let c = t.setup().await;
    // Stop the import after storing its key but before committing the database row.
    let mut writer = t.state.db.acquire().await.unwrap();
    sqlx::query("BEGIN IMMEDIATE").execute(&mut *writer).await.unwrap();
    let fields = [
        ("file", Some("repo.p12"), b"keystore:repo:pw".as_slice()),
        ("password", None, b"pw".as_slice()),
    ];
    let import = t.form("PUT", "/api/keystore/fdroid", &fields, Some(&c));
    let index = async {
        let dir = t.state.config.files_dir().join("keystores");
        while !std::fs::read_dir(&dir)
            .is_ok_and(|mut files| files.any(|f| f.unwrap().file_name().to_string_lossy().ends_with(".keystore")))
        {
            sleep(Duration::from_millis(10)).await;
        }
        let unlock = async {
            sleep(Duration::from_millis(100)).await;
            sqlx::query("ROLLBACK").execute(&mut *writer).await.unwrap();
        };
        tokio::join!(t.get_raw("/api/public/repo"), unlock).0
    };
    let (result, (status, _, bytes)) = timeout(Duration::from_secs(5), async { tokio::join!(import, index) })
        .await
        .expect("key import and signing deadlocked");
    assert_eq!(result.status, 200);
    assert_eq!(status, 200);
    let repo: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        repo["fingerprint"],
        result.body["certificate_sha256"].as_str().unwrap().to_ascii_uppercase()
    );
}

#[tokio::test]
async fn patch_paths_survive_changing_to_the_build_directory() {
    let t = spawn().await;
    let dir = tempfile::tempdir_in(".").unwrap();
    let relative = std::path::PathBuf::from(dir.path().file_name().unwrap());
    let config = supermorph::Config::for_data_dir(relative.clone());
    let state = supermorph::AppState::init_with(config, t.state.services.clone())
        .await
        .unwrap();
    let jar = relative.join("tools").join("desktop.jar");
    std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
    std::fs::write(&jar, b"fixture").unwrap();
    sqlx::query(
        "INSERT INTO tool_version(kind,version,path,active,installed_at) VALUES (?, '2.7.0', ?, 1, unixepoch())",
    )
    .bind("morphe-desktop")
    .bind(jar.to_str().unwrap())
    .execute(&state.db)
    .await
    .unwrap();
    let work = state.config.builds_dir().join("1");
    let desktop = state.desktop.path().await.unwrap();
    state.db.close().await;
    assert_eq!(work.join(&desktop), std::path::absolute(&jar).unwrap());
    assert!(work.join("input.apk").is_absolute());
}
