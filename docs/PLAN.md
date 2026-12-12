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
- JVM: per-job timeout + configurable `-Xmx` (Low-memory friendly).

## 4. Patch sources

- Multiple Morphe-format `.mpp` sources, added by GitHub repo URL. Bundles carry an Ed25519 signature (checked with `PatchBundleSignature.verify`). The official source is pre-pinned to the key in `morphe-signing.pub`; custom sources pin their signer on first fetch, and a later change of signer is rejected. Unsigned custom bundles are allowed but flagged.
- Per-source **pre-release toggle**.
- Each source is **pinned** to a resolved release; a newer release is detected and recorded → may trigger rebuilds.
- ReVanced `.rvp` not supported.

## 5. APK sources

Behind a `Source` trait (`list_versions`, `fetch(package, version) -> apk|apkm|xapk|apks`):
1. **Manual upload** (`.apk`, `.apkm`, `.xapk`, `.apks`).
2. **Google Play** via the `gpapi` crate (email + AAS token from a disposable account; setup docs). **Spike first** to confirm split-APK support for YouTube; fallback: bundle the `apkeep` binary.
3. Later: mirrors (APKMirror/APKPure/Uptodown) — easy to add, not in v1.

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
  - default: bundle's **Recommended** version; if the source lacks it, next **Supported** version.
  - options: **pin exact version**, **allow experimental**, **allow `--force`** (off by default).
- **Architectures:** checkboxes per profile — `arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86` — all checked by default; unchecked ones are stripped via `--striplibs`.

## 8. Builds & jobs

- Job queue in SQLite, single worker (patching is RAM-heavy).
- **Triggers:** change-driven — new patch-bundle release or new target app version (poll every few hours). Manual "build now" always available.
- Live logs + status via SSE.
- Build record: bundle version(s), app version, effective patch selection + options snapshot, morphe-desktop version, result JSON, duration, artifact. One-click **rebuild**.
- Retention: keep last N builds per profile, prune old originals/logs.

## 9. Signing

- One APK keystore for all builds, generated on first boot (password from env) **or uploaded** (BKS/PKCS12 + alias + passwords), validated by test-signing a tiny APK. Warning when replacing: breaks updates for installed apps.
- Export keystore from admin UI; nag banner until it has been backed up.
- Separate key for signing the F-Droid index.

## 10. Distribution

- **Web**: public download page listing latest build per profile (+ history), checksums.
- **F-Droid repo**: properly **signed** index (v1 jar + v2 entry) → works with stock F-Droid, Droid-ify, Neo Store, Obtainium.
- **Obtainium** export JSON.
- Artifacts served by streaming from local storage or via signed S3 URLs.

## 11. Storage & config

- **DB:** SQLite via `sqlx` (migrations, compile-checked queries).
- **Files:** `object_store` — local dir by default, S3/MinIO/R2 via config. Holds original APKs, patched APKs, bundles, option uploads, logs.
- **Env (bootstrap only):** `DATA_DIR`, `BASE_URL`, `S3_*`, `KEYSTORE_PASSWORD`, `SECRET_KEY` (encrypts secrets in DB), `ADMIN_*`.
- **DB/UI:** patch sources, Play credentials (encrypted), poll schedule, JVM memory, retention, etc.
- **Backup:** "Export backup" zip (DB + keystores + option uploads; no APKs). Restore from the setup wizard.

## 12. Data model (sketch)

```
admin(id, username, password_hash, created_at)
session(id, admin_id, expires_at)
setting(key, value_json)
secret(key, ciphertext)                          -- AAS token, etc.
tool_version(id, kind['morphe-desktop'], version, path, active)
patch_source(id, name, repo_url, prerelease, pinned_release, latest_release, verified, enabled)
bundle(id, source_id, version, file_key, metadata_json, fetched_at)
app(id, package_name, name, icon_color, apk_source['upload'|'play'])
apk_file(id, app_id, version, version_code, kind, file_key, sha256, fetched_at)
profile(id, app_id, name, enabled, version_mode, pinned_version,
        allow_experimental, allow_force, abis_json)
profile_source(profile_id, source_id)            -- which bundles apply
selected_patch(profile_id, bundle_source_id, patch_name)
seen_patch(profile_id, bundle_source_id, patch_name)
option_value(profile_id, bundle_source_id, patch_name, key, value_json)
option_file(id, file_key, original_name, sha256)
job(id, profile_id, trigger, status, queued_at, started_at, finished_at)
build(id, job_id, profile_id, app_version, bundle_versions_json,
      selection_snapshot_json, tool_version, result_json, artifact_key,
      sha256, size, log_key, status)
keystore(id, purpose['apk'|'fdroid'], file_key, alias, created_at, backed_up_at)
```

## 13. API outline

```
POST /api/setup                 first-run admin + optional backup restore
POST /api/auth/login|logout     GET /api/auth/me
GET/POST/PATCH/DELETE /api/sources[/:id]      POST /api/sources/:id/refresh|apply-update
GET  /api/sources/:id/bundle   pinned bundle: manifest, per-app summaries, all patches (UI filters by app)
GET/POST/PATCH/DELETE /api/apps[/:id]         GET /api/apps/available (packages the bundles support)
POST /api/apps/:id/upload       (step 5)       POST /api/apps/:id/profiles {name, copy_from?}
GET/PATCH/DELETE /api/profiles/:pid           (the last profile of an app can't be deleted)
GET/PUT /api/profiles/:pid/selection          POST …/selection/reset {source_id?}
POST /api/profiles/:pid/option-files (multipart, 50 MB)   DELETE /api/option-files/:id
POST /api/profiles/:pid/build                 GET /api/builds[/:id]   POST /api/builds/:id/rebuild
GET  /api/events                              SSE
GET/PUT /api/settings           /api/settings/play   /api/settings/keystore (upload/export)
GET/POST /api/tools/morphe      (versions, update, activate)
GET  /api/backup                POST /api/backup/restore
— public —
GET /downloads  /repo/*  /obtainium.json  /healthz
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
| 5 | Automation | Google Play source (gpapi spike first), version targeting, change detection + auto rebuild |
| 6 | Distribution | Signed F-Droid repo, Obtainium feed |
| 7 | Polish | S3 backend, keystore upload/export, backup/restore, retention pruning, morphe-desktop update/rollback |

## 16. Open risks

- `gpapi` split-APK support unverified → spike in M5; fallback `apkeep` binary.
- Helper depends on the `morphe-patcher` API inside the desktop jar (public classes: `PatchKt.loadPatchesFromJar`, `Patch`, `Option`, `Compatibility`, `PatchBundleManifest`, `PatchBundleSignature`); API changes in Morphe may need helper updates — pin and test against each new desktop release before activating.
- Option schema fields in `patches-list.json` not verified verbatim; helper output (from the patcher itself) is the source of truth.
- Distributing patched proprietary APKs: keep to LAN/personal use.
