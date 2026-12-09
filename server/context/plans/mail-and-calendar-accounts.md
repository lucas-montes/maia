# Plan: mail-and-calendar-accounts

**Status:** in progress (approved 2026-12-09). T01, T08 and T09 are done. T02 and T03 are built and wait for a real sign-in (`docs/connect-mail-accounts.md`); try it before T04.
Replaces `outlook-calendar-sync`, which was Outlook-only, calendar-only and read-only.

## Change summary

Connect Outlook and Gmail accounts to maia. From the desktop app the user can
read mail, tag it, delete it, write drafts, and create calendar events (tasks). The
server owns sign-in, tokens, sync and every provider call. The desktop reads the
synced rows through `maia-read` and asks the server for every change.

APIs: Gmail API + Google Calendar API, and Microsoft Graph. Not IMAP.

## Decisions

| # | Question | Status |
|---|---|---|
| D1 | Capabilities | **decided**: read, tag and delete mail; write drafts; create calendar events |
| D2 | What a tag is | **decided**: the provider's own (Gmail label, Outlook category), so it also shows in Gmail and Outlook. Maia's `tags` table stays separate |
| D3 | What delete does | proposed: move to the provider's trash, with Undo. Never a permanent delete |
| D4 | Sending | **decided**: not for now. Drafts are sent from Gmail or Outlook |
| D5 | How much mail | **decided**: the last 90 days; bodies fetched when opened, then cached |
| D6 | Events | **decided**: a calendar event is a task, shown in the desktop Calendar. One made in maia stays in maia (and syncs to the phone like any task); nothing is written to Google or Outlook. Their events are read in as tasks. No attendees or invitations |
| D7 | Phone | proposed: no mail on the phone. Events reach it because they are tasks |

## Scopes

| Need | Google | Microsoft Graph |
|---|---|---|
| Mail | `gmail.modify` | `Mail.ReadWrite` |
| Events | `calendar.events.readonly` | `Calendars.Read` |
| Category list | — | `MailboxSettings.ReadWrite` (confirm in T02) |
| Account and refresh | `access_type=offline` | `User.Read`, `offline_access` |

`gmail.modify` technically permits sending; Google has no narrower scope that
covers this set. D4 is therefore enforced by maia having no send code. On
Graph, sending needs a separate `Mail.Send`, which is not requested.

## Constraints

- **Mail HTML is hostile.** The desktop has `csp: null` and `withGlobalTauri:
  true`, so script from a mail in the main document could call Tauri commands.
  Mail never goes through `setHtml`. Show plain text by default; HTML is
  sanitized in Rust and shown in an `<iframe sandbox>` without `allow-scripts`
  or `allow-same-origin`, with its own CSP blocking remote content. Links open
  in the system browser.
- **The callback cannot send a Bearer key.** Exempt that exact path in
  `src/auth.rs`, and accept it only with a single-use `state` that expires after
  10 minutes and is tied to its PKCE verifier.
- **The server listens on the LAN.** All mail and account routes, callback
  included, accept loopback peers only, so the phone's sync key cannot reach mail.
- **Tokens never enter the database, the logs or the desktop.** They live in
  `accounts.json` (0600) beside the overlay, written only by the server. Not in
  the overlay: the desktop writes that too, and `update_overlay` has no lock.
- **Provider first.** A change calls the provider, then stores what it returned.
  A failed call changes nothing locally. There is no offline write queue.
- The new tables are server-only; the phone sync contract does not change.
- **The phone pushes its whole task list, then pulls.** Any server-side change to a
  task it already has needs the guard in `handlers::tasks` (T09), or a stale phone
  undoes it. A new task is safe: the phone does not have its id yet.

## Non-goals

Sending, permanent deletion, attachments in drafts, invitations, recurring event
creation, shared mailboxes, filters, push notifications, AI over mail, and
importing receipts or statements from attachments (a good follow-up plan).

## One-time setup by the user

Written for the user in `docs/connect-mail-accounts.md`; keep it in step with the
Settings page. Microsoft's app must allow work and personal accounts, because maia
signs in through `/common`, which refuses a personal-only app.

## Task stack

- [x] T01: Schema and reads (status:done)
  - Goal: `mail_accounts` (provider, address, status, last sync, last
    error), `mail_cursors`, `mail_messages`, `mail_labels`, `mail_message_labels`,
    `task_events` (which provider event a task came from). Provider ids are unique per account. Reads in `maia-read`.
  - Done when: the migration applies to a copy of a real database; read tests pass.
  - Verify: `cargo test -p maia -p maia-read`
  - Evidence (2026-12-09): migration v24, `maia_read::mail`. `cargo test --workspace`
    passes. A copy of the real database went v23 to v24 with row counts unchanged and integrity ok.

- [ ] T02: Sign-in and tokens (status:in_progress, only the real sign-ins are left)
  - Built: `server/src/mail_accounts/` (sign-in, refresh, disconnect; `access_token`
    is how T04 onward reach an account) and `server/src/handlers/mail_accounts.rs`:
    `GET /mail-accounts`, `POST /mail-accounts/connect` (answers with the address to
    open), `DELETE /mail-accounts/:id`, and the callback, `GET /accounts/callback`.
    Every later mail route goes in that file's `routes()`, which is loopback only.
  - Client ids come from the overlay, read on each use, so no restart:
    `accounts.google.{client_id, client_secret}`, `accounts.microsoft.client_id`.
  - Evidence (2026-12-09): 14 tests against a fake provider (reused, expired and
    unknown `state`, a LAN peer, a missing permission, token rotation, two callers
    at once, `invalid_grant`, disconnect, file mode); the real binary gives the right
    addresses, refuses the LAN and logs no code.
  - Left: one real connection per provider, which needs the user's registrations and
    is easiest after T03. Google documents `http://127.0.0.1:port` but not a path on
    it; if it refuses `/accounts/callback`, answer at `/` for Google.

- [ ] T03: Accounts in Settings (status:in_progress, only the real sign-ins are left)
  - Built: Settings > Mail accounts (`desktop/src/views/settings/mailAccounts.ts`):
    client ids and secret, Connect, Reconnect, Disconnect, state, last sync and
    error. It looks for the new account every 2 s while a sign-in is under way, and
    whenever the window gets the focus back. Saving a client asks for no restart.
  - Evidence (2026-12-09): cargo, vitest and tsc pass, including one test that the
    server reads the clients where the desktop writes them; the page driven in
    headless chromium (wrong id, save, connect, arrival, reconnect, disconnect,
    server down, leaving while waiting).
  - Left: the browser round trip with both providers, together with T02.

- [ ] T04: Mail sync (status:open)
  - Goal: a loop shaped like `src/fx.rs`, every 5 minutes, plus a refresh route.
    Gmail uses `historyId`; Graph uses delta per folder with immutable ids. An
    expired cursor causes a full resync. Honour `Retry-After`.
  - Done when: fake responses prove that a repeated sync adds nothing, remote
    deletes and label changes arrive, and one failing account does not stop another.
  - Verify: `cargo test -p maia`

- [ ] T05: Read mail (status:open)
  - Goal: a Mail page with account and tag filters, search over synced mail, a
    list; a message opens as its own page with a way back. Follows `desktop-ui-redesign`
    (D5a: the right side is reserved for the chat drawer).
  - Done when: a hostile fixture (script, `onerror`, `javascript:` link, remote
    image, form, CSS import) runs nothing and makes no network request.
  - Verify: sanitizer tests; the fixture in headless chromium and in the real
    app, since Tauri uses WebKitGTK.

- [ ] T06: Tag and delete (status:open)
  - Goal: add, remove and create tags; move to trash; Undo.
  - Done when: changes show in Gmail and Outlook, and a provider error leaves
    the local row unchanged. No code path calls a permanent message delete.
  - Verify: `cargo test -p maia`; manual check on one test mail per provider.

- [ ] T07: Drafts (status:open)
  - Goal: new, reply and edit in plain text, saved to the provider's Drafts.
    Replies keep their thread. "Open in Gmail/Outlook" to send.
  - Done when: a draft round-trips with accents and several recipients, header
    injection through subject or recipients is rejected, and a draft changed
    elsewhere is not silently overwritten.
  - Verify: `cargo test -p maia`; manual check per provider.

- [x] T08: Create events in the desktop calendar (status:done)
  - Goal: New event in the Calendar (since T09 on the task page): title, day, optional start
    and end, notes. `create_event` posts a task to `/tasks` with `carryOver` off,
    so the phone does not move a past event to today.
  - Boundaries: one day, no repeat, no tags.
  - Evidence (2026-12-09): `cargo test --workspace`, vitest and tsc pass; the form
    driven in headless chromium (errors, server down, save, grid, up next); an
    equivalent task accepted and pulled back from a server on a copy of the real data.

- [x] T09: Edit and delete events on the desktop (status:done)
  - Goal: a task has its own page (`desktop/src/views/taskPage.ts`, the shared item
    page) to read, create, edit and delete it. `PUT` and `DELETE /tasks/:id` in
    `server/src/handlers/tasks.rs`.
  - The guard: `task_phone_rows` (schema v25) keeps the row as the phone last saw
    it, from a desktop change until `GET /tasks` serves the new one. A push in
    between is merged per field: what the desktop changed stays, the rest is the
    phone's. Both changed the same field: the desktop wins, because the phone also
    moves and cancels past tasks by itself. A desktop delete is final.
  - Boundaries: a repeating task, or one synced from a provider, is refused (409).
    A pull whose answer is lost on the way still counts as pulled.
  - Evidence (2026-12-09): 7 tests in `handlers::tasks`; the page driven in headless
    chromium; stale pushes after an edit and a delete, over HTTP on a copy of the
    real data. **Not done yet:** one sync with the real phone.

- [ ] T10: Google and Outlook events as tasks (status:open)
  - Goal: sync the primary calendar from 30 days back to 90 ahead, recurrences
    expanded by the provider, into `tasks` + `task_events`, one task per day.
    The provider owns title, day, time and existence; the phone's done state and
    tags are kept. Disconnecting an account tombstones its tasks first. `/agenda`
    then finds them as `nextMeeting` without a change.
  - Needs: T02, T03 and the guard from T09.
  - Done when: all-day, multi-day, past-midnight and DST-crossing events land on
    the right days, a repeated sync changes no `updated_at`, and an event removed
    remotely is not revived by a phone push.
  - Verify: `cargo test -p maia`; one real calendar per provider.

- [ ] T11: Validation and cleanup (status:open)
  - Goal: full tests, the Nix build, and the packaged service writing
    `accounts.json` under `ProtectHome=read-only`. Search logs and the database
    for tokens. Write `context/mail/` as current state; update the overview,
    glossary, `waybar-agenda.md` and the map.
  - Verify: `cargo test --workspace`; `nix build`; a real day of sync on both.

## Risks

- Google may change what an unverified personal app can do with restricted Gmail
  scopes. Try the real sign-in in T02 before building T04 onward.
- A Google password change revokes tokens with Gmail scopes. `reconnect` must be
  visible on the Mail page, not only in Settings.
- Work or school accounts may need administrator consent.
- Cached mail is plaintext in `maia.db` and its migration snapshots.
