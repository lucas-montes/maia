# Waybar: the `/agenda` endpoint and the Maia modules

`GET /agenda` (`src/handlers/agenda.rs`) is what Waybar shows on the left of the bar. It is
Bearer-authed like every other route; the key is `sync_api_key` in the secrets file
(`~/.config/maia/secrets.json` on luctop).

## Response

```json
{
  "overdue":  [{"id": "...", "title": "Pay rent", "dueDate": 1762300800000, "dueTimeMinutes": 720}],
  "dueToday": [{"id": "...", "title": "Water the plants", "dueDate": 1762387200000, "dueTimeMinutes": null}],
  "events":   [{"id": "...", "title": "Standup", "date": 1762387200000, "startTimeMinutes": 540, "endTimeMinutes": 570}],
  "nextEvent": {"id": "...", "title": "Standup", "date": 1762387200000, "startTimeMinutes": 540, "endTimeMinutes": 570},
  "waiting":  {"receiptsToCheck": 3, "receiptsFailed": 0, "statements": 1}
}
```

- `overdue` / `dueToday`: not-done tasks with a `due_date`. A date-only deadline is due at the end
  of its day (`due_instant_ms`); the notifier (`src/notifier.rs`) uses the same rule. Sorted by when due.
- An **event** is a not-done task with `start_time_minutes`, on its `date` (local midnight). Without
  an end time it is over once it starts. `events` = today's that have not ended, by start;
  `nextEvent` = the first that has not ended on any day, possibly in progress, else `null`.
- Recurring series are **not expanded** here: only existing rows count (the phone materializes
  occurrences; client-side expansion lives in `desktop/src/lib/recurrence.ts`).
- `waiting` is `maia_read::dashboard::waiting`, the desktop Overview's "waiting for you", so the bar
  and the Overview always agree.

## The Waybar side (`~/.dotfiles/home-manager/modules/waybar/`)

Not deployed by this repo. One Nushell script, `agenda.nu`, packaged with
`pkgs.writers.writeNuBin` as `waybar-maia` (built-in `http get` and JSON, no curl or jq; the build
runs `nu-check`), takes a subcommand:

| Module | Part | Shows | Classes |
|---|---|---|---|
| `custom/maia-tasks` | `tasks` | `⚠ 1 overdue · 📋 2 today` or `✓ nothing due`; tooltip with lateness and times. Shows `⚠ maia` when the key or server fails | `overdue`, `due-today`, `clear`, `error` |
| `custom/maia-events` | `events` | `● X until 14:21`, `⏰ X in 7m` (< 1 h), `📅 17:00 X`, `📅 sam. 12 09:00 X`; tooltip lists today's | `now`, `soon` (< 15 min), `today`, `later` |
| `custom/maia-inbox` | `inbox` | `🧾 n · ⚠🧾 n · 🏦 n`; hidden when nothing waits | `waiting`, `failed` |

Every module polls every 60 s and on click runs `waybar-maia open`: it focuses a Hyprland window
whose class matches `maia` or whose title is `Maia`, else starts `maia-ui`. An empty `text` hides a
module. `MAIA_URL` / `MAIA_SECRETS` override the server and key file, for testing against a
standalone server.
