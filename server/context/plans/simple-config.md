# Simple config: Nix renders it, serde parses it

**Status:** completed 2026-12-10 in the checkout; not deployed (needs `nixos-rebuild switch`).

## Goal
One direction, no merging: `services.maia` (Nix) → `/etc/maia/config.json` → one
`serde::Deserialize` struct with defaults. Secrets sit in one hand-edited file whose
*path* Nix renders (`secrets_file`); nothing writes it but the user. Changes take effect
on `systemctl restart maia` and reopening the desktop app.

## Shape
- `/etc/maia/config.json` (`maia_read::config::File`, `deny_unknown_fields`, every field
  defaulted): `database`, `bind_addr`, `open_firewall` (shown only), `secrets_file`,
  `media_dir`, `notes_dir`, `archive_dir`, `seed_dir`, `base_currency`, `pdftotext_bin`,
  `models`, `tasks`, `statements { root, intake_dir, store_dir }`,
  `trading212 { enabled, environment, lookback_days }`, `fx { enabled, interval_hours, base_url }`.
- `secrets.json` (`maia_read::config::Secrets`, `deny_unknown_fields`, mode 0600):
  `{ sync_api_key, models: { <id>: key }, trading212: { api_key, api_secret },
  mail: { google: { client_id, client_secret }, microsoft: { client_id } } }`.
  Default path `$XDG_CONFIG_HOME/maia/secrets.json`; a missing file is empty.
- `Config` is resolved data: every path with a default is a plain `PathBuf`, worked out
  once at load. No accessor methods for defaults, no overlay, no legacy keys.
- `maia serve` refuses to start without `sync_api_key` (no built-in default key).
- Mail refresh tokens move from beside the overlay to `<dataDir>/mail_tokens.json`
  (server state, not config). None existed yet.

## Tasks

### T01 — Typed config in `maia-read` — [x]
- Boundaries: `server/read/src/config.rs` only.
- Done: `File` + `Secrets` structs; `Config::load`/`from_parts`; resolved paths; legacy
  `model_api`/`api_key`/`LEGACY_MODEL_ID`/overlay code gone; unknown keys and bad JSON
  in either file are errors.
- Verify: `cargo test -p maia-read config`.
- Evidence: 69 maia-read tests pass, including unknown keys (`statments`, the old
  `api_key` and `models.<id>.api_key` shapes) and a broken secrets file as errors.

### T02 — Server follows — [x]
- Boundaries: `server/src/**`.
- Done: call sites use fields; `serve` refuses an empty key; `Accounts` takes clients
  from `Config` and tokens from `<db_dir>/mail_tokens.json`; tests compile and pass.
- Verify: `cargo test -p maia`.
- Evidence: 369 server tests pass. Standalone `maia serve` with a temp config:
  no key → "no sync key: set `sync_api_key` in …secrets.json"; with one, the right
  key 200 and a wrong one 401; a `typo` key in secrets → "unknown field `typo`".

### T03 — Desktop backend — [x]
- Boundaries: `desktop/src-tauri/src/**`.
- Done: `save_secrets` and `SecretsPatch` removed; `read_settings` reports
  `secretsFile`, `effective`, set/unset flags; `test_model` uses the stored key;
  appearance file path unchanged.
- Verify: `cargo test -p maia-ui`.
- Evidence: 23 maia-ui tests pass, including every invoked command registered.

### T04 — Desktop Settings screen read-only — [x]
- Boundaries: `desktop/src/views/settings/**`, `desktop/src/lib/api.ts`.
- Done: secret rows show set/not set and name the secrets-file key; no edit forms,
  Generate, Clear or restart notice; Test and Show/Copy key stay.
- Verify: `pnpm test`, `pnpm build` (tsc).
- Evidence: `tsc --noEmit` clean; 292 vitest tests pass. Not looked at in a live
  window.

### T05 — NixOS module — [x]
- Boundaries: `nix/module.nix`.
- Done: `secretsFile` option (default `~/.config/maia/secrets.json`); renders the new
  shape; `xdg.configHome` removed (mkRemovedOptionModule); overlay dir no longer
  created or granted.
- Verify: `nix eval` of a test NixOS config rendering the JSON, parsed by `maia status`.
- Evidence: a nixosSystem with the module and `~/.dotfiles/services/maia.nix`
  renders the new shape (`statements.root`, top-level `trading212`, `secrets_file`);
  `maia --config <rendered> status` parses it and reads the live database (v26).

### T06 — Validation and cleanup — [x]
- Done: workspace tests green; rendered config parses; user's secrets reshaped into
  `~/.config/maia/secrets.json` (old `config.json` left for the user to delete);
  docs (README, `docs/connect-mail-accounts.md`) and context (`overview.md`,
  `receipts/reading.md`, `context-map.md`) describe the new state; this plan marked done.
- Evidence: `~/.config/maia/secrets.json` (0600) made from the old overlay with jq
  (`api_key` → `sync_api_key`, `models.<id>.api_key` → `models.<id>`); the new
  binary loads it with the rendered config.
- Deploy (user): `nixos-rebuild switch`, then `sudo systemctl restart maia`. Until then the running service and an
  installed desktop keep using the old files; a desktop built from this checkout
  rejects the old `/etc/maia/config.json` (unknown keys).
