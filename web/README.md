# SuperMorph web UI

SvelteKit (Svelte 5) with shadcn-svelte, built as a static site that the Rust server serves.

```sh
bun install
bun run dev      # http://localhost:5173, talks to `cargo run` on :8080
bun run check    # svelte-check
bun run test     # vitest
bun run build    # static site in build/
```

Use `bun x` (or `bunx`) for one-off CLIs, for example `bun x shadcn-svelte@latest add <component>` or `bun x sv add <add-on>`.

The API types in `src/lib/api/gen` are generated: `cargo test` in the repo root rewrites them.

## Browser regression test

Run `bun install` and `bun run build` here, then run the following command from the repository root with Node and Playwright Chromium installed. To use an existing Chrome or Edge installation, set `BROWSER_EXECUTABLE` to its executable path.

```sh
cargo test --test builds_api browser_regressions -- --ignored --nocapture
```

The test starts disposable servers on loopback with fake patching and store services. It checks the production UI on desktop and mobile, including a delayed save, build, QR dialog and download. Set `UI_SCREENSHOTS` to an absolute directory to save selector screenshots.
