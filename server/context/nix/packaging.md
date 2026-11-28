# Nix Packaging

How the workspace, the Rust dependency caching, the pnpm frontend, the Tauri desktop app, and the flake outputs are built. Code of truth: `nix/packages.nix`, `flake.nix`, `nix/module.nix` (all at the monorepo root).

## Package graph

```
workspace src (root, mobile/ cut out; filterCargoSources + statement fixtures)
        |
        +--> maia-deps        buildDepsOnly, scoped -p maia (server deps only)
        |      |
        +<----+
        |
        +--> maia             buildPackage -p maia, reuses maia-deps, runs the server tests
        |
        +--> frontend         pnpm (pnpm_11) + vite, fetchPnpmDeps v4 offline deps
        |      |
        |<-----+   (tauri.conf build.frontendDist points at this drv)
        |
        +--> tauri (maia-ui)  crane-tauri buildTauriApp: its own maia-ui-deps + app build
        |      (src = ../desktop, cargoRoot = ../. workspace root, --manifest-path desktop/src-tauri)
        +--> maia-desktop     tauri.wrappedApp (wrapGAppsHook3 runtime glue)
```

The server and the desktop are built separately, each with its own dependency cache. They share no
compiled artifacts (cargo resolves different features for each, so a shared cache would save little).
`maia-ui` depends on `maia-read` and `ai`, not on `maia`, so a server-only change does not rebuild the
desktop; a `maia-read` change rebuilds both.

## Flake outputs (`flake.nix`)

- `packages.<system>.maia` — the HTTP API; what the NixOS service runs.
- `packages.<system>.frontend` — static vite build; exported because `tauri.conf.build.frontendDist` consumes it.
- `packages.<system>.maia-desktop` — wrapped desktop app; what `services.maia.desktop.enable` installs.
- `packages.<system>.chrome-ext` — a plain copy of `server/chrome_ext/`.
- `apps.<system>.maia` / `ui` / `default`.
- `nixosModules.default` — imports with `self` threaded in; referencing `self.packages` directly from the module would be circular, which is why the flake passes the packages through.

## Layout of `nix/packages.nix`

- One source for the workspace: `lib.cleanSourceWith` over the repo root, `mobile/` cut out, `craneLib.filterCargoSources` plus `/fixtures/statements/` (the CSV parser tests read them). One `Cargo.lock` at the root.
- **Every server cargo call is scoped to `-p maia`** (`commonArgs.cargoExtraArgs = "--locked -p maia"`), the deps build included. Unscoped, `buildDepsOnly` runs `cargo check --workspace`, which compiles the Tauri crate's GTK/WebKit/dbus `-sys` crates — and the server build has none of their system libraries, so it fails with `failed to run custom build command for libdbus-sys`. That is how `nix build .#maia` broke after the monorepo merge put the desktop crate in the workspace (fixed 2026-11-28).
- `cargoArtifacts = craneLib.buildDepsOnly commonArgs`: one fingerprint-stable target tree for the server deps; `maia` reuses it via `buildPackage // { inherit cargoArtifacts; }`. `crane-tauri` builds its own (`maia-ui-deps`) with the Tauri system libraries.
- Frontend: `lib.fileset` whitelist (package.json, pnpm-lock.yaml, pnpm-workspace.yaml, tsconfig, vite config, index.html, `src/`), `pnpmDeps = pkgs.fetchPnpmDeps { fetcherVersion = 4; pnpm_11; }`,
and `pnpm build` in `buildPhase`; the install phase copies `dist/.` to the output root (asset root == drv root, no `dist/` nesting). Touching the lockfile requires updating

`frontend.passthru.pnpmDepsHash` (`nix eval .#frontend.passthru.pnpmDepsHash`, `nix hash prepend sri`).

- `tauri = crane-tauri.lib.buildTauriApp { src = ../desktop; cargoRoot = ../.; inherit frontend; }`: the crane-tauri layer rewrites `frontendDist` to the built frontend drv and tunes the linux bundle; `maia-desktop = tauri.wrappedApp` adds `wrapGAppHook3` so GSettings/GIO/pixbuf/GStreamer resources resolve from the Nix closure.

## Vendoring utoipa-swagger-ui's download

`utoipa-swagger-ui`'s build script can't `curl`/`reqwest` its Swagger UI bundle in the sandbox, so the GitHub `v5.17.12` archive (the version utoipa-swagger-ui 7.1.0 defaults to) is `fetchurl`ed and handed over via `SWAGGER_UI_DOWNLOAD_URL = "file://<zip>"` in `swaggerEnv`, which is merged into `commonArgs` and passed along as `craneArgs` for the Tauri build.

`swaggerZipSetup` is the load-bearing piece: the build script does `std::fs::copy(<store zip>, <out_dir>)`, and Rust's `fs::copy` prefers `copy_file_range(2)` while only falling back to a read+write loop on a few specific errors. From a read-only `/nix/store` mount (`ext4 ro` on this host) the syscall returns `EACCES`, so the build script *panics with PermissionDenied* where `cp(1)` would quietly fall back to read/write. The `preBuild` hooks therefore materialize a writable local copy (`staged-swagger-ui.zip` in the build dir) and repoint `SWAGGER_UI_DOWNLOAD_URL` at it before cargo runs. The deps build (`buildDepsOnly`) never runs the utoipa build script — `utoipa-swagger-ui` is feature-gated, so the first run is the app build — but the preBuild rides in `commonArgs` anyway.

## Gotchas hit while building

- **`fs::copy` EACCES from store**: see above. Two misdiagnoses cost most of the debugging time: (1) blaming the general-purpose flag / UT extra field in GitHub's zip (a `zip -X` re-zip was added and later removed as a red herring), and (2) blaming a stale/cached OUT_DIR from reused cargoArtifacts — in truth the deps target contains no swagger artifacts at all, because the crate is feature-gated and its build script only first runs in the app build. `cp(1)` of the same source succeeded, which is what hid the syscall-level cause.
- **Untracked source files are invisible to flakes**: `nix eval`/`nix build` on a git-flake with a dirty tree only sees *tracked* files. New files that have never been `git add`ed or committed don't hit the fileset evaluated from `nix/packages.nix`, so a fresh eval builds the previously committed (possibly stale) layout.
- **`nix develop` non-interactive shells have no stdenv functions**: `genericBuild`/`runHook` are not defined because `stdenv/setup` isn't sourced; `source "$stdenv/setup"` in an inner `bash -ic` is the escape hatch for debugging crane phases. `--keep-failed` is unreliable through the daemon on this host (`keep-failed = false` in nix.conf), so an in-place debug `preBuild` in the packaging was more productive.

## Related

- `context/plans/maia-desktop-split.md` — why the desktop app is a client of the server rather than embedding it (the architectural decision this packaging serves).
- `context/plans/maia-read-crate.md` — the crate split this graph reflects: `maia` writes, `maia-read` is shared, `maia-ui` reads.
- `context/plans/maia-headless-server.md` — the server packaging/service side: `/etc/maia/config.json`, user ownership, shared DB — the pieces `nix/module.nix` leans on.

External references worth keeping: `crane` docs (https://github.com/ipetkov/crane) for `buildDepsOnly`/`buildPackage` semantics and `cargoArtifacts` reuse; nixpkgs `fetchPnpmDeps` for `fetcherVersion 4`.
