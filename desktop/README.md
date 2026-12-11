# Maia desktop (`maia-ui`)

The Tauri desktop app of Maia. It reads `maia.db` read-only through the `maia-read` crate and
saves every change through the Maia server's HTTP API, so the server must be running
(`services.maia`, or `maia serve`). Pages managed on the phone (templates, goals, repeating
tasks, meals, weigh-ins) are shown here but changed on the phone.

Plain TypeScript, Tailwind and Chart.js; no UI framework. How the app is built, the standard
every page follows and what each page shows: `server/context/desktop/ui.md`.

## Layout

- `src/main.ts`, `src/router.ts`, `src/shell/`: the window, the sidebar, addresses like
  `#/goals/<id>`.
- `src/ui/`: the shared parts (list page, item page, form, pager, charts).
- `src/views/`: one file or folder per page.
- `src/lib/`: data types and calls (`api.ts`), palettes and appearance, page logic with tests.
- `src-tauri/`: the Tauri commands (reads through `maia-read`, writes over HTTP) and the
  appearance file.

## Run and check

```bash
cd desktop
pnpm install
pnpm tauri dev      # the app, against the config in /etc/maia/config.json
pnpm test           # vitest
pnpm build          # type-check and bundle
cargo test -p maia-ui
```

The packaged app is built by Nix: `nix build .#maia-desktop` from the repository root. New
files are only seen by the flake once git tracks them.
