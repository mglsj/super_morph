# Development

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

See [PLAN.md](PLAN.md) for the design.
