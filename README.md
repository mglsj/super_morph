# SuperMorph

Self-hosted server that downloads Android apps, patches them with [Morphe](https://github.com/MorpheApp), and serves the results to your devices. See [docs/PLAN.md](docs/PLAN.md) for the full design.

**Status:** build step 2: admin login, patch sources (download, signature pinning, update detection) and a patch browser.

## Development

Requirements: Rust (stable), Node 22+ with pnpm, and a JDK 21+ (`javac`, `jar`, `java`).

```sh
# Metadata helper (downloads morphe-desktop to compile against, or pass its path)
helper/build.sh

# API server on :8080 (data goes to ./data)
cargo run -p supermorph

# Web UI with hot reload on :5173, proxying /api to :8080
cd web && pnpm install && pnpm dev
```

`cargo test` runs the server tests, `cd web && pnpm test` the UI tests; `cargo test` also regenerates the TypeScript API types in `web/src/lib/api/gen`.

To serve the built UI from the Rust server: `cd web && pnpm build`, then run the server with `WEB_DIR=web/build`.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `DATA_DIR` | `data` | Database and stored files |
| `BIND` | `0.0.0.0:8080` | Listen address |
| `BASE_URL` | – | Public URL; `https://` turns on secure cookies |
| `WEB_DIR` | `web/build` | Built SvelteKit app |
| `JAVA_BIN` | `java` | Java 21+ executable |
| `HELPER_JAR` | `helper/build/supermorph-helper.jar` | Metadata helper |
| `MORPHE_DESKTOP_JAR` | – | Use this morphe-desktop jar instead of downloading the latest release |
| `GITHUB_TOKEN` | – | Avoids GitHub's 60 requests/hour anonymous limit |
| `ADMIN_USERNAME` | `admin` | Initial admin (only used when no admin exists) |
| `ADMIN_PASSWORD` / `ADMIN_PASSWORD_FILE` | – | Initial admin password (only used when no admin exists) |

Locked out? `SUPERMORPH_NEW_PASSWORD='…' supermorph reset-admin` sets a new password (add `--username` to rename). This also ends all sessions.
