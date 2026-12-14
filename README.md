# SuperMorph

Self-hosted server that downloads Android apps, patches them with [Morphe](https://github.com/MorpheApp), and serves the results to your devices. See [docs/PLAN.md](docs/PLAN.md) for the full design.

**Status:** all 7 build steps done: patch sources, apps with build profiles and a full patch selector, builds with live logs, and a public download page at `/downloads`. APKs are uploaded, or downloaded from Google Play (latest version) or APKPure (older versions). Every few hours the server checks for new patch releases and app versions and rebuilds what changed. Phones get the builds as updates through a signed F-Droid repo or Obtainium. Secrets are encrypted, signing keys can be uploaded and exported, the whole setup can be backed up and restored, and it runs in Docker.

## Running with Docker

```sh
docker compose up -d
```

Then open `http://<server>:8080` and create the admin account, or restore a backup. Data lives in the `data` volume. Set `BASE_URL` to the address phones use in `compose.yaml`, and secrets such as `SECRET_KEY` or `GITHUB_TOKEN` in a `.env` file next to it (see the comments in `compose.yaml`). Images for amd64 and arm64 are built by CI (`.github/workflows/ci.yml`) and pushed to GHCR.

## Backups and keys

More patch bundles: **Community patches** on the Patch sources page (or in Add app, when no bundle patches the app) opens [morphe-patches.software](https://morphe-patches.software), the directory the Morphe app links to. Its bundles are made by their own authors; add one by pasting its repository into Add source.

Settings → **Signing keys**: download each keystore and see its passwords, or replace it with your own (PKCS12, JKS or BKS; the repo key must be RSA). Replacing the APK key stops installed apps from updating; replacing the repo key changes the fingerprint phones pinned. The dashboard says when the APK key hasn't been backed up.

Settings → **Backup** downloads a zip encrypted with your passphrase: database, keystores, patch bundles and option uploads (no APKs; they are downloaded and built again). Restore it from the setup page of a new server. Passwords in the database are encrypted with `SECRET_KEY`, or with `DATA_DIR/secret.key` when unset; keep that file with the data if you copy the data directory instead.

## APK sources

Each app takes its original APKs from uploads only, Google Play, APKPure, or Google Play then APKPure (app page → APK source). A stored APK of the target version is always used first; downloads are kept with the uploads.

- **Google Play** only serves the latest version of an app, which is often newer than the patches support. It needs a Google account: use a spare one, since Google can lock accounts used this way. Sign in on the Settings page with the one-time `oauth_token` cookie from [accounts.google.com/EmbeddedSetup](https://accounts.google.com/EmbeddedSetup) (the page explains how to get it); SuperMorph exchanges it for a lasting token, stored in the database. Split APKs are packed into an `.apks`.
- **APKPure** has older versions too, through its unofficial app API (as used by EFF's apkeep). It is a third-party mirror, so:
- **Signing keys are pinned.** The first APK of an app (uploaded or downloaded) records its signing certificate; any later APK signed with another key is refused, so a tampered mirror download can't get in. Key rotation (an APK whose lineage includes the pinned key) is accepted. If a developer really changes keys, forget the key on the app page.
- **APKMirror** is not downloaded from automatically. When no store has the APK a build needs, the failed build and the app page link to an APKMirror search for that version, as the Morphe app does: download it there and upload it on the app page. The APK source card has the same link (**Find on APKMirror**) at any time.

With the profile set to **Recommended**, builds target the patch bundle's recommended version when it can be had (stored or offered by a store), otherwise the supported version with the most patches that can.

## Getting updates on phones

The Downloads page (`/downloads`, public) is where visitors who aren't signed in land, with an **Admin sign in** button. It lists the latest build of each profile, and how to add the server to an app store. Both ways have a **QR code** to scan with the phone's camera when the page is open on a computer:

- **F-Droid repo** at `/repo`, for F-Droid, Droid-ify and Neo Store: "Add the repository" opens the client with the address and fingerprint filled in. The index (v1 and v2, as fdroidserver writes them) is signed with the repo's own key, made the first time the repo is read. Each app's **published** profile (a switch on the app page; one per app, the first by default) contributes its last 3 builds, so a bad build can be rolled back from the phone.
- **Obtainium**: "Add to Obtainium" per app, or the import file at `/obtainium.json`. Apps are followed through the F-Droid repo by version code.
- **Version codes.** A patched APK keeps the original app's version code, so a rebuild with new patches would look like the installed app. SuperMorph gives each build a version code above every earlier build of the app (1.0 code 100, rebuilt: 101, 102, …; a release whose own code is higher keeps it) and signs the APK after, so app stores offer every rebuild as an update.

The repo's address comes from `BASE_URL` when set, otherwise from the address the page was opened with. Name and description are on the Settings page. App icons are taken from the built APKs (adaptive and vector icons are drawn into PNGs).

Old builds are pruned after each build: Settings → Builds sets how many are kept per profile (default 5; the latest successful build and the repo's builds always stay). morphe-desktop is updated, or switched back to an earlier version, under Settings too.

## Development

Requirements: Rust (stable), Bun 1.4+, and an OpenJDK 21+ build such as Temurin (`javac`, `jar`, `java`). Oracle's JDK can't sign patched APKs: it rejects the signing library bundled in morphe-desktop.

```sh
# Metadata helper (downloads morphe-desktop to compile against, or pass its path)
helper/build.sh

# API server on :8080 (data goes to ./data)
cargo run -p supermorph

# Web UI with hot reload on :5173, proxying /api to :8080
cd web && bun install && bun run dev
```

`cargo test` runs the server tests, `cd web && bun run test` the UI tests; `cargo test` also regenerates the TypeScript API types in `web/src/lib/api/gen`.

To serve the built UI from the Rust server: `cd web && bun run build`, then run the server with `WEB_DIR=web/build`.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `DATA_DIR` | `data` | Database and stored files |
| `BIND` | `0.0.0.0:8080` | Listen address |
| `BASE_URL` | – | Public URL; `https://` turns on secure cookies |
| `WEB_DIR` | `web/build` | Built SvelteKit app |
| `JAVA_BIN` | `java` | Java 21+ executable (OpenJDK build) |
| `JAVA_MEMORY` | `2g` | Java heap for a build (`-Xmx`), until changed in Settings |
| `BUILD_TIMEOUT_MINUTES` | `30` | A build running longer is stopped, until changed in Settings |
| `KEYSTORE_PASSWORD` | random | Password of the signing keystore the first build creates |
| `SECRET_KEY` | `DATA_DIR/secret.key` | Encrypts passwords and tokens in the database |
| `S3_BUCKET` | – | Store files in this S3 bucket instead of `DATA_DIR/files` |
| `S3_REGION` / `S3_ENDPOINT` | `us-east-1` / – | Region, and the endpoint of S3-compatible stores (MinIO, R2) |
| `S3_ACCESS_KEY_ID` / `S3_SECRET_ACCESS_KEY` / `S3_PREFIX` | – | Credentials, and a key prefix in the bucket |
| `HELPER_JAR` | `helper/build/supermorph-helper.jar` | Metadata helper |
| `MORPHE_DESKTOP_JAR` | – | Use this morphe-desktop jar instead of the ones installed from Settings |
| `GITHUB_TOKEN` | – | Avoids GitHub's 60 requests/hour anonymous limit |
| `ADMIN_USERNAME` | `admin` | Initial admin (only used when no admin exists) |
| `ADMIN_PASSWORD` / `ADMIN_PASSWORD_FILE` | – | Initial admin password (only used when no admin exists) |

Locked out? `SUPERMORPH_NEW_PASSWORD='…' supermorph reset-admin` sets a new password (add `--username` to rename). This also ends all sessions.
