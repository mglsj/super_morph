# SuperMorph — Plan

A self-hosted server that downloads Android APKs, patches them with [Morphe](https://github.com/MorpheApp), and serves the results to devices on the local network. It replaces [AutoMorph](https://github.com/holjab/AutoMorph) with authentication, a full patch selector modelled on the Morphe Android manager, reliable version targeting, and a cleaner UI.

**Stack:** Rust (axum) · SvelteKit (static SPA) · Tailwind v4 + shadcn-svelte · SQLite (sqlx) · Java helper · Java 21 · Docker

---

## 1. Users & access

- **One admin** (the owner). Only the admin can manage apps, sources, profiles, builds, settings.
- **Downloads are public on the LAN** (hosted locally only): web download page, F-Droid repo, Obtainium feed — no auth.
- Admin auth: argon2 password hash, HttpOnly session cookie, CSRF protection.
- Bootstrap: first-run setup wizard **or** `ADMIN_USERNAME` + `ADMIN_PASSWORD` / `ADMIN_PASSWORD_FILE` — applied **only when no admin exists**; ignored afterwards.
- CLI: `supermorph reset-admin` for lockout recovery.

## 2. Architecture

```
┌──────────────── Docker image ────────────────┐
│  supermorph (Rust, axum)                     │
│   ├─ /api/*        JSON REST (admin)         │
│   ├─ /api/events   SSE (job status, logs)    │
│   ├─ /repo/*       F-Droid repo (signed)     │
│   ├─ /obtainium.json                         │
│   ├─ /healthz                                │
│   └─ /*            SvelteKit static SPA      │
│  worker (in-process, 1 job at a time)        │
│   ├─ java -jar morphe-desktop-*-all.jar patch│
│   └─ java -cp morphe-desktop.jar:helper.jar  │
│        → patch metadata JSON                 │
│  SQLite (sqlx)   object_store (local | S3)   │
└──────────────────────────────────────────────┘
```

### Repo layout
```
crates/server      axum API, worker, sources, scheduler
crates/fdroid      F-Droid index generation + signing (split out if it grows)
web/               SvelteKit (adapter-static), Tailwind v4, shadcn-svelte
helper/            Java: loads .mpp via the desktop jar, dumps metadata JSON
docker/            multi-stage Dockerfile, compose.yaml
docs/
```
TS API types are generated from Rust (`ts-rs` or `specta`).

## 3. Morphe integration

- **Patching:** shell out to the official `morphe-desktop-*-all.jar` (`patch` subcommand) with `-p bundle.mpp`, `-e/-d`, `-O key=value` or `--options-file`, `--keystore …`, `--striplibs`, `-r result.json`, `-o out.apk`, `--exclusive`, `--force` only when allowed by profile.
- **Metadata:** Java helper (`helper/`, compiled with plain `javac` against the desktop jar; no Gradle/Kotlin toolchain) run with the desktop jar on its classpath so it always uses the same `morphe-patcher` as the build. Outputs JSON per bundle:
  - patch: `name, description, default, category, compatiblePackages[{packageName, name, appIconColor, apkFileType, formFactor, signatures, targets[{version, versionCodes, isExperimental, minSdk}]}], options[]`
  - option: `key, title, description, required, type, default, values (presets), explicitKind (Folder/FilePath/Files/Image/Color/IntSlider/FloatSlider/IntRange/FloatRange), sliderBounds, allowedExtensions`
- **Tool versions:** the first time a jar is needed the server installs the latest stable morphe-desktop release (or uses `MORPHE_DESKTOP_JAR`). After that it never changes on its own: the admin UI (step 7) shows the current version, an **Update** button, and keeps previous jars for rollback.
- JVM: per-job timeout + configurable `-Xmx` (Low-memory friendly). Env for now: `JAVA_MEMORY` (default `2g`), `BUILD_TIMEOUT_MINUTES` (default 30); moves to the settings UI in step 7.
- **Java vendor:** use an OpenJDK build (Temurin in the image). Oracle JDK refuses the unsigned BouncyCastle provider shaded into the desktop jar, so signing fails with "JCE cannot authenticate the provider BC"; the build error says so.
- **Options file (verified, step 4):** each build writes one entry covering all its bundles (with a single entry the CLI uses it whatever bundles are passed) listing every patch: `{"enabled": true, "options": {…all values…}}` for applied ones, `{"enabled": false, "options": {…defaults…}}` for the rest (without options the CLI warns the file is out of date). Patches are keyed by name, so same-named patches in two sources of one profile collide. Uploaded files are passed as local paths; Folder options get their zip unpacked into a directory.
- **Helper commands:** `dump <bundle>` (metadata), `inspect <apk>` (package, version, ABIs via Morphe's `ApkInspector`; accepts .apk/.apkm/.xapk/.apks), `new-keystore <out> <alias>` (password from `SUPERMORPH_KEYSTORE_PASSWORD`; written by Morphe's own `ApkSigner`, so the CLI can read it).
- morphe-desktop keeps a `morphe-data` folder next to its jar (in `DATA_DIR/tools`); builds don't depend on it.

## 4. Patch sources

- Multiple Morphe-format `.mpp` sources, added by GitHub repo URL. Bundles carry an Ed25519 signature (checked with `PatchBundleSignature.verify`). The official source is pre-pinned to the key in `morphe-signing.pub`; custom sources pin their signer on first fetch, and a later change of signer is rejected. Unsigned custom bundles are allowed but flagged.
- Per-source **pre-release toggle**.
- Each source is **pinned** to a resolved release; a newer release is detected and recorded, and applied by the update check unless the admin turns that off (setting `apply_source_updates`, on by default) → may trigger rebuilds.
- ReVanced `.rvp` not supported.

## 5. APK sources

Per app (`apk_source`): **upload** only, **play**, **apkpure**, or **auto** (Play, then APKPure). Stores sit behind an `AppStores` trait (`versions`, `download`, `play_sign_in`), faked in tests. A stored APK of the target version is always used first; downloads become `apk_file` rows with an `origin`.
1. **Manual upload** (`.apk`, `.apkm`, `.xapk`, `.apks`).
2. **Google Play** via the `gpapi` crate. The spike showed Play serves **only the latest version** (often newer than the patches support), so it can't be the only store. Sign-in: the one-time `oauth_token` cookie from accounts.google.com/EmbeddedSetup is exchanged for an AAS token (stored in the DB; encrypted in step 7). A device profile (gpapi codename, default `px_9a`) decides the splits; base + splits are packed into an `.apks`. gpapi's futures aren't `Send`, so each call runs on its own blocking thread.
3. **APKPure** via its unofficial app API (`api.pureapk.com/m/v3/cms/app_version`, read with apkeep's regular expressions): many older versions, as `.apk` or `.xapk`, no account.
- **Signer pinning:** the helper's `inspect` reports the verified signing certificates (with rotation lineage) of the APK, or of every APK in a bundle, which must agree. The app's first APK pins its current certificate, and must carry one of the certificates the patches list for the app (`compatiblePackages[].signatures`) when they list any, so a doctored mirror download can't set the pin; any APK whose lineage lacks the pin is refused (upload 400, build fails). The admin can forget the pin.

## 6. Patch selector (mirrors Morphe Android manager)

### Persistence semantics
- **Selection** per (profile, bundle): full list of selected patch names **plus a "seen patches" snapshot** of every patch present in the bundle at last save.
  - On bundle update: a patch not in the snapshot is *new* → gets its `default`. A seen-but-unselected patch stays off. A removed patch keeps its row, is skipped at read, and is flagged in the UI; saving only replaces rows of patches in the current bundle, so a patch that comes back keeps its old choice.
  - A save carries the bundle version it was made against and is refused (409) if the source has moved on, so new patches can't be recorded as seen without having been shown.
- **Options**: only user-changed values stored (JSON-encoded). Read against the current declaration; values that no longer coerce/validate are dropped (default applies) and surface a warning badge.
- File/Image/Folder option values: uploaded per profile to object storage (`option_file`); the stored value is a marker `sm-file:<id>` that the build step swaps for a local path. A Folder option takes a `.zip`, unpacked at build time. Markers must point at the profile's own files and match the option's `allowedExtensions`. Deleting an upload forgets the saved values that use it.
- Option values are validated against the declared type, slider/range bounds and colour format (`#RRGGBB`, `#AARRGGBB` or an `@…` resource). The default and the patch's presets are always accepted, and `null` means "not set", allowed unless the option is required (Morphe values are `T?` whatever the declared type says).

### UI
- Sections: universal patches separate; app patches grouped by `category`.
- Search across name + description; section filter chips.
- Badge for **default-off** patches ("Expert"-style) and **new** patches. Patches incompatible with the target version are shown greyed out and skipped at build unless the profile allows `--force` (the stored choice is kept). Morphe has no required-patch flag; required *options* block builds until set.
- Version badges (first + "+N").
- Option count chip → foldout editor with type-appropriate widgets: switch, number, slider, text, string list, color picker, preset dropdown (with custom value), file/image upload.
- Option badges: **required** (error tone when missing), **changed** (click to reset).
- Profile-level actions: **Reset to defaults** (forgets the saved selection); per source **Defaults / All / None**. Filters: All, Selected, Changed from default, New. Unsaved edits are kept in the page and saved in one PUT; leaving with unsaved edits asks first.
- App accent colour from `appIconColor`.

## 7. Apps, profiles, versions

- Model: **App → Profile → Build**. Multiple profiles per app (second profile needs the package-rename patch to co-install).
- Version targeting per profile:
  - default: bundle's **Recommended** version if it can be had (stored, or offered by the app's stores at the last check); else the supported version with the most patches (newest on ties) that can; else the recommended one (the build then says what to upload).
  - options: **pin exact version**, **allow experimental**, **allow `--force`** (off by default).
- **Architectures:** checkboxes per profile — `arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86` — all checked by default; unchecked ones are stripped via `--striplibs`.

## 8. Builds & jobs

- Job queue in SQLite, single worker (patching is RAM-heavy). One table, `build`, is both the job and its record (status `queued → running → succeeded|failed|cancelled`). Builds left `running` by a stopped server are marked failed at start. One queued/running build per profile (a partial unique index; 409 otherwise).
- **APK choice:** a build uses the newest stored APK of the profile's target version, or one picked explicitly (`apk_file_id`, e.g. an older version). None stored → it is downloaded from the app's stores in order (§5); a file a store gives that is refused (wrong version or signer) moves on to the next store. Nothing works → the build fails saying which version to upload.
- **Patch choice:** the profile's selection; a selected patch whose targets don't list the APK's version is skipped (logged and recorded) unless the profile allows `--force`. A version a patch lists only as experimental counts only with **allow experimental**. A selected, applicable patch with an empty required option fails the build before Java runs; so does nothing applicable being selected.
- Rebuild = same profile and APK with the **current** selection and bundles (the record keeps what the old build used, including the APK's name and SHA-256). If that APK was deleted, rebuild is refused (409); start a new build instead. An APK a queued or running build uses can't be deleted. Cancel stops the Java process. Each build runs in `DATA_DIR/work/<id>`, removed afterwards.
- Events: `/api/events` (admin) sends `build` (status changes) and `build_log` (`index`, `line`) events; a client that falls behind gets `lagged` and refetches. `GET /api/builds/:id/log` returns the live lines while running, the stored log after.
- **Triggers:** change-driven. A check (every `check_every_hours`, default 6, 0 = off; or `POST /api/check`) refreshes the enabled sources and applies their updates (setting `apply_source_updates`), records the versions each app's stores offer (`store_version`), and queues an `auto` build for every enabled profile whose **fingerprint** (target version + each source's bundle version) differs from its last non-cancelled build's, when the target can be had (setting `auto_build`). A build that failed after getting its APK has the fingerprint too, so it isn't retried until something changes; one that failed without an APK (a store was down) is retried by the next check. The last check's report is kept and shown on the Settings page. Manual "build now" always available.
- Live logs + status via SSE.
- Build record: bundle version(s), app version, effective patch selection + options snapshot, morphe-desktop version, result JSON, duration, artifact. One-click **rebuild**.
- Retention: keep last N builds per profile, prune old originals/logs.

## 9. Signing

- One APK keystore for all builds, generated by the first build (password from `KEYSTORE_PASSWORD`, else random and kept in the DB; encrypted with `SECRET_KEY` in step 7) **or uploaded** (step 7). morphe-desktop only takes the password as a command-line flag, so it is visible to other local users in the process list while a build runs; acceptable on a single-admin host. (BKS/PKCS12 + alias + passwords), validated by test-signing a tiny APK. Warning when replacing: breaks updates for installed apps.
- Export keystore from admin UI; nag banner until it has been backed up.
- Separate key for signing the F-Droid index.

## 10. Distribution

- **Web**: public download page (`/downloads`, data from `GET /api/public/downloads`) listing the latest succeeded build of each enabled profile, with checksums; files at `/dl/<build id>/<App-version-Profile>.apk`, served only for those listed builds. History stays in the admin UI (`GET /api/builds/:id/apk`, admin only).
- **F-Droid repo** at `/repo`: index-v1.json/.jar and entry.json/.jar + index-v2.json in fdroidserver 2.x's format (version 20002), the jars JAR-signed (SHA256withRSA) with the repo's own key (`keystore` purpose `fdroid`, made on first read); the fingerprint is the SHA-256 of its certificate. Works with stock F-Droid, Droid-ify, Neo Store, Obtainium. Each app's **published** profile (`profile.publish`, one per app, the first by default) contributes its last 3 succeeded builds; APKs are `/repo/<package>_<versionCode>.apk`. Indexes are made on demand and cached until the listed builds, name or address change. Address: `BASE_URL/repo`, else from the request's `Host` (indexes are kept for up to 4 addresses; more reuse one, so made-up hosts can't make it sign endlessly). App icons in the index are left for later. Deleting the published profile publishes the app's first remaining one.
- **Version codes**: patched APKs keep the original's code, so a patch-only rebuild wouldn't be an update. morphe-desktop writes an unsigned APK; the helper's `finish` sets the version code (never lower than any earlier succeeded build of the app, from any profile: one more than the highest when the APK's own code isn't already above it, so rebuilds, a switch of the published profile and releases that bump their code by little all reach phones as updates) by rewriting only AndroidManifest.xml in place, then signs as morphe-desktop would, and reports what the index needs (package, versions, SDKs, permissions, ABIs, signer; `build.output`).
- **Obtainium** import file at `/obtainium.json` and per-app `obtainium://app` links: each app follows the F-Droid repo (`overrideSource: FDroidRepo`) with `useVersionCodeAsOSVersion`, so raised version codes count as updates.
- Artifacts served by streaming from local storage or via signed S3 URLs.

## 11. Storage & config

- **DB:** SQLite via `sqlx` (migrations, compile-checked queries).
- **Files:** `object_store` — local dir by default, S3/MinIO/R2 via config. Holds original APKs, patched APKs, bundles, option uploads, logs.
- **Env (bootstrap only):** `DATA_DIR`, `BASE_URL`, `S3_*`, `KEYSTORE_PASSWORD`, `SECRET_KEY` (encrypts secrets in DB), `ADMIN_*`.
- **DB/UI:** patch sources, Play account (AAS token; encrypted with `SECRET_KEY` in step 7), poll schedule, JVM memory, retention, etc.
- **Backup:** "Export backup" zip (DB + keystores + option uploads; no APKs). Restore from the setup wizard.

## 12. Data model (sketch)

```
admin(id, username, password_hash, created_at)
session(id, admin_id, expires_at)
setting(key, value_json)                         -- automation, play account, last_check
tool_version(id, kind['morphe-desktop'], version, path, active)
patch_source(id, name, repo_url, prerelease, pinned_release, latest_release, verified, enabled)
bundle(id, source_id, version, file_key, metadata_json, fetched_at)
app(id, package_name, name, icon_color, apk_source['upload'|'play'|'apkpure'|'auto'],
    signer_sha256, checked_at, check_error)
store_version(app_id, store, version, version_code, seen_at)   -- offered at the last check
profile(id, app_id, name, enabled, version_mode, pinned_version,
        allow_experimental, allow_force, abis_json, publish)
profile_source(profile_id, source_id)            -- which bundles apply
selected_patch(profile_id, bundle_source_id, patch_name)
seen_patch(profile_id, bundle_source_id, patch_name)
option_value(profile_id, bundle_source_id, patch_name, key, value_json)
option_file(id, file_key, original_name, sha256)
apk_file(id, app_id, version, version_code, min_sdk, architectures_json, is_bundle,
         original_name, file_key, sha256, size, uploaded_at, origin, signers_json)
build(id, profile_id, trigger, status, apk_file_id, app_version, target_version, fingerprint, version_code, output_json, plan_json
      (bundles, patches + options, skipped, abis, force), tool_version, report_json,
      error, artifact_key, artifact_name, sha256, size, log_key,
      queued_at, started_at, finished_at)          -- job and record in one
keystore(id, purpose['apk'|'fdroid'], file_key, alias, password,
         certificate_sha256, created_at, backed_up_at)
```

## 13. API outline

```
POST /api/setup                 first-run admin + optional backup restore
POST /api/auth/login|logout     GET /api/auth/me
GET/POST/PATCH/DELETE /api/sources[/:id]      POST /api/sources/:id/refresh|apply-update
GET  /api/sources/:id/bundle   pinned bundle: manifest, per-app summaries, all patches (UI filters by app)
GET/POST/PATCH/DELETE /api/apps[/:id] (PATCH {name?, apk_source?})   GET /api/apps/available (packages the bundles support)
GET /api/apps/:id/versions   POST /api/apps/:id/check (ask its stores now)   DELETE /api/apps/:id/signer
GET/POST /api/apps/:id/apks (multipart, 2 GB)  DELETE /api/apks/:id       POST /api/apps/:id/profiles {name, copy_from?}
GET/PATCH/DELETE /api/profiles/:pid           (the last profile of an app can't be deleted)
GET/PUT /api/profiles/:pid/selection          POST …/selection/reset {source_id?}
POST /api/profiles/:pid/option-files (multipart, 50 MB)   DELETE /api/option-files/:id
POST /api/profiles/:pid/build {apk_file_id?}  GET /api/builds?app_id&profile_id&before&limit
GET/DELETE /api/builds/:id   GET …/log|apk   POST …/rebuild|cancel   GET /api/keystore
GET  /api/events                              SSE
GET /api/settings   PUT /api/settings/automation   PUT/DELETE /api/settings/play {email, oauth_token, device?}
POST /api/check                 full update check now (409 while one runs)
PUT /api/settings/repo {name, description}   PATCH /api/profiles/:pid {publish}
/api/settings/keystore (upload/export, step 7)
GET/POST /api/tools/morphe      (versions, update, activate)
GET  /api/backup                POST /api/backup/restore
— public —
GET /downloads  /api/public/downloads  /api/public/repo (address, fingerprint, links)  /dl/:build/:file
GET /repo/{index-v1.jar,index-v1.json,entry.jar,entry.json,index-v2.json,<package>_<code>.apk}  /obtainium.json  /healthz
```

## 14. Quality

- Unit tests for selection/options merge logic and bundle-update scenarios (new/removed patch, changed option type, invalid value).
- Integration tests with a tiny fixture bundle + APK.
- `tracing` structured logs to stdout.
- GitHub Actions: lint/test, multi-arch image (amd64 + arm64).

## 15. Milestones

| # | Milestone | Contents |
|---|-----------|----------|
| 1 | Skeleton | Cargo workspace, axum, migrations, object_store, admin setup/login (+env bootstrap, reset-admin), SvelteKit shell w/ shadcn |
| 2 | Sources | Patch sources CRUD, release fetching/pinning, signature check, Java helper → metadata, patch browser |
| 3 | Selector | Apps, profiles, full patch selector + option editor, seen-snapshot semantics, option file uploads, ABI checkboxes |
| 4 | Builds | Manual APK upload, job queue, morphe-desktop invocation, SSE logs, build history, web downloads, keystore generation — **first usable release** |
| 5 | Automation | Google Play + APKPure sources, signer pinning, version targeting, change detection + auto rebuild |
| 6 | Distribution | Signed F-Droid repo, Obtainium feed, version codes raised per rebuild |
| 7 | Polish | Encrypt DB secrets (keystore password, Play token) with `SECRET_KEY`, S3 backend, keystore upload/export, backup/restore, retention pruning, morphe-desktop update/rollback |

## 16. Open risks

- APKPure's API is unofficial and may change or break; signer pinning keeps a bad download out, and uploads still work. Play needs a spare account that Google may lock. Split APKs from Play were checked end to end with YouTube (base + 3 splits packed into an `.apks`, merged by morphe-desktop).
- Helper depends on the `morphe-patcher` API inside the desktop jar (public classes: `PatchKt.loadPatchesFromJar`, `Patch`, `Option`, `Compatibility`, `PatchBundleManifest`, `PatchBundleSignature`); API changes in Morphe may need helper updates — pin and test against each new desktop release before activating.
- Option schema fields in `patches-list.json` not verified verbatim; helper output (from the patcher itself) is the source of truth.
- Raised version codes run ahead of the app's own: after rebuilds, a sideloaded official APK of the same version looks older. Harmless (it is signed differently, so it can't replace the patched app anyway).
- Disabled profiles (not built automatically) also leave the repo and the downloads page; publish a profile that builds.
- Distributing patched proprietary APKs: keep to LAN/personal use.
