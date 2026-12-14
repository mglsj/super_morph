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
