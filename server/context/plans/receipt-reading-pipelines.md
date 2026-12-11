# Plan: receipt-reading-pipelines

**Status:** in progress (approved 2026-12-11; canvas: https://claude.ai/artifact/9xpoeCKVX7eNKrHgv7CW3Y). T01–T05 done; T06 next.

## Change summary

Local models misread receipts in the same ways every time, and which models
read what can only be changed in Nix with a restart. This plan:
1. asks for the receipt more explicitly (prompt + expanded schema) and cleans
   each answer in code before it is saved;
2. moves models, task pipelines and per-field trust into the database, edited
   from a desktop page, applied without a restart;
3. adds two-step routes (an OCR model transcribes, another model fills the
   schema) and a merge of several readings by per-field trust.

## Evidence (live DB copy, 2026-12-11)

| Model | ok readings | `website` not a web address | `vat_number` not a VAT number | year not `20xx` |
|---|---|---|---|---|
| gemma4:e2b | 157 | 77 | 138 | 142 |
| gemma4:12b | 1 | 1 | 1 | 1 |
| gemini-3.6-flash | 60 | 0 | 0 | 1 |
| gemini-4-hydrogen, nemotron | 26 | 0 | 0 | 0 |

- Dates: the schema asks for ISO `date-time`; small models copy the printed
  digits into the ISO slots in printed order (18.09.2026 → `1809-09-20`). The
  time is always right. The `date` check only fails future days.
- Field filling: every nullable field gets *something* nearby. `vat_number`
  mostly gets the VAT-code line (`A 5,50%`, `C 25,0 %`): receipts print a code
  letter per rate and the schema has nowhere to put it. `website` gets the
  address line, `tax_id` gets `CB SANS CONTACT`.
- The instruction is one sentence (`ai::model::RECEIPT_INSTRUCTION`).

## Decisions (user, 2026-12-11)

- Models, task pipelines and trust live in the **database**, edited from the
  desktop. Nix only **seeds models** (insert the ones missing, never overwrite
  an edit). `services.maia.tasks` goes away. API keys stay in the secrets file.
- A pipeline expresses: **ordered fallback routes**, **two-step routes**
  (OCR → extract), and **per-field trust** for merging readings.
- Not wanted: a different schema or prompt per model.
- Errors are kept in one log and deleted after a retention period (user,
  2026-12-11). Model quality figures are computed over that same window.

## Constraints

- The server is the only writer; reads go in `maia-read` (decision 2026-11-28).
- What the model answered stays untouched in `receipt_readings.raw_text`; the
  cleaned reading is `parsed_json`.
- A user's correction is never overwritten by a merge or a cleaning.
- Local models still share one call slot per host (`share_hosts`); a two-step
  route holds a slot per step, not across both.
- UI follows `context/desktop/ui.md`; the design goes on a canvas first.

## Non-goals

- Writing API keys from the desktop (the secrets file stays hand-edited).
- Per-model schemas or prompts.
- Training or fine-tuning; picture pre-processing (crop, deskew).

## Task stack

- [x] T01: Explicit prompt and expanded schema (status:done)
  - Goal: a system prompt with rules: copy text exactly; a field the receipt
    does not print is null; never put one field's text in another; `date` as
    printed (`18.09.2026 14:03`), not converted. Per-field descriptions with
    what it is *not* (website: "a domain such as lidl.hr; never the street
    address"; vat_number: "country prefix + digits; never a rate line").
    New fields: `vat[].code` and `items[].vat_code` (the letter A/B/C a receipt
    prints per rate), `phone`, `time` folded into `date`. The instruction moves
    from `ai` into `server/src/receipt_ocr.rs`.
  - Boundaries: `receipt_ocr.rs`, `ai::model` (takes the instruction as an
    argument), `receipt_completeness.rs` for the new fields. v1/v2 readings
    still deserialise.
  - Done when: schema tests cover the new fields; `prompt_hash` and
    `schema_hash` change; five saved receipts read again with gemma4:e2b and
    gemini give a `vat[].code` and no rate line in `vat_number`.
  - Verify: `cargo test -p maia`; re-read 5 receipts on a DB copy, compare
    `receipt_readings` before/after.

- [x] T02: Clean every reading before it is saved (status:done)
  - Goal: `receipt_normalize.rs`, run on each `ok` answer: the date read day
    first (`dd.mm.yy[yy]`, `dd/mm/yy[yy]`, ISO accepted, with or without time)
    and saved as ISO; `website` kept only if it looks like a domain (an address
    goes to `address` when that is empty); `vat_number` kept only as prefix +
    digits (a rate line is dropped); `tax_id` must hold digits, and a valid
    SIRET/SIREN/OIB sets `tax_id_kind`. Each change is listed in the reading's
    checks as `cleaned`.
  - Boundaries: the cleaning never invents a value; `raw_text` unchanged.
  - Done when: unit tests for each rule using the real bad values above;
    replaying the 158 saved gemma answers through it fixes the date on most.
  - Verify: `cargo test -p maia`; replay script over a DB copy (scratchpad),
    counts in the task evidence.

- [x] T03: Stricter checks (status:done)
  - Goal: `date` fails before 2000; new checks `website` and `vat_number` on
    shape. They count toward completeness, and a date before 2000 is a missing
    key field. The planned "more than 2 years old" rule was dropped: the
    database holds 27 real receipts from 2023–2025 (folder imports).
  - Verify: `cargo test -p maia`.
  - Evidence (2026-12-11): `cargo test -p maia` 419 passed (9 new tests in
    `receipt_normalize`, `receipt_checks`, `receipt_ocr`); `cargo test -p ai` ok.
  - Evidence T02: replaying the cleaning over the 244 saved `ok` answers:
    gemma4:e2b 157 answers, 97 websites and 139 VAT numbers fixed, 120 tax
    numbers dropped, failed checks 482 → 197; Gemini answers unchanged. Old
    answers' dates were already scrambled into ISO, so only re-reading fixes
    them.
  - Evidence T01: 5 receipts re-read with gemma4:e2b on a DB copy (standalone
    server, local only): all 5 dates right (`1809-09-20` → 2026-09-18,
    `3107-07-20` → 2026-07-31 …), 4 of 5 give `vat_code`, websites only when
    printed. Still wrong: 3 of 5 lines do not add up to the total, and no
    tax number was read on any (null rather than garbage). 20–37 s each.

- [x] T04: Models and pipelines in the database (status:done)
  - Goal: migration with `ai_models` (id, provider, model, base_url, vision,
    max_concurrent, requests_per_minute, enabled, seeded_from_nix),
    `ai_pipelines` (task, position, route: one model, or OCR model → extract
    model with/without the picture), `ai_field_trust` (task, field group,
    ordered model ids). Seed: each Nix model inserted if missing; on the first
    run only, today's `tasks` lists become one-model routes so nothing stops
    working. Reads in `maia-read`. `AppState` holds the model set and chains
    behind a swap, rebuilt on every change; calls under way finish on the old
    chain; health and slots stay with the model id.
  - Boundaries: `nix/module.nix` drops `tasks` (with a warning naming the
    Settings page); keys still from the secrets file by model id.
  - Done when: a DB copy migrates, the seeded pipelines equal today's config,
    and a pipeline change takes effect without a restart.
  - Verify: `cargo test -p maia -p maia-read`; standalone server on a DB copy.
  - Evidence (2026-12-11): migration v30 (`ai_models`, `ai_routes`,
    `ai_field_trust`, `ai_settings`); `maia_read::ai_setup`, `src/ai_setup.rs`,
    `AppState::ai/chain/reload_ai`. `cargo test -p maia -p maia-read` 422 + 58
    passed, 3 new tests (seeding once, enabled/vision chains, reload without
    restart). A copy of the live DB went v29 → v30, integrity ok, 243 receipts;
    the first start seeded 9 models (`nix`) and 4 pipelines equal to
    `/etc/maia/config.json` (duplicate ids dropped); `/models/health` takes
    its task list from them. `nix/module.nix`: `models` and `tasks` say they
    only seed. Left for T09: the desktop's Settings still reads the config
    file's models and tasks, and `ocrEnabled` there too.

- [x] T05: Pipeline API (status:done)
  - Goal: `GET/POST/PATCH/DELETE /ai/models` (never returns keys; says whether
    a key is set), `GET/PUT /ai/pipelines/:task`, `GET/PUT /ai/trust/:task`,
    `POST /ai/models/:id/test` (one small call). Refuses: a picture step on a
    non-vision model, an unknown id, deleting a model a pipeline uses (409
    names the pipelines).
  - Verify: `cargo test -p maia`. (The OpenAPI document lists no handler
    paths in this codebase, so there is nothing to add there.)
  - Evidence (2026-12-11): `handlers/ai_setup.rs` (loopback only), writes in
    `src/ai_setup.rs` (`Refusal` → 404/409/400). Two HTTP tests: add, 409 on a
    taken id, 400 on an unknown provider, vision rules for one- and two-step
    routes, a pipeline change seen at once by `/models/health`, `null`
    clearing `baseUrl`, delete refused while used, field trust groups
    validated, deduplicated and dropped with their model. `cargo test -p maia
    -p maia-read`: 424 + 58 passed. A handler must let go of its connection
    before `reload_ai` (a one-connection pool otherwise waits 30 s).

- [ ] T06: Two-step routes (status:open)
  - Goal: a route `ocr → extract`: the OCR model is asked for the receipt's
    text (plain, line by line); the extract model gets that text (and the
    picture, if the route says so) and fills the schema. Both calls are
    `receipt_readings` rows sharing the run, with a new `step` column
    (`ocr`/`extract`/`read`); the OCR text is kept. A failed step fails the
    route and the chain moves on.
  - Done when: glm-ocr → gemma4:e2b and glm-ocr → text model run on 5 saved
    receipts; their checks are compared with gemma4:e2b alone.
  - Verify: `cargo test -p maia` (fake models); real run on a DB copy.

- [ ] T07: Merge readings by per-field trust (status:open)
  - Goal: field groups (shop: merchant/brand/tax/address…; date; totals and
    payment; VAT; lines). When a run has several `ok` readings (read-each,
    escalation), the current reading takes each group from the most trusted
    model whose value passes its checks; without trust set, today's rule (most
    complete) applies. The reading records which model gave each group;
    Compare shows it.
  - Boundaries: never over a correction; lines are one group (not merged line
    by line).
  - Verify: `cargo test -p maia`; vitest for Compare.

- [ ] T08: Error log with retention (status:open)
  - Goal: table `model_errors` (at, task, model_id, document kind + id, run_id,
    kind, field, seen, detail). One row per failed call (outcome other than
    `ok`: quota, rate limit, timeout, network, bad JSON, schema mismatch…),
    per value the cleaning dropped or moved (T02: field, what the model wrote,
    what was done), and per failed check (T03). Written for every task
    (receipts, statements, matching). A daily prune deletes `model_errors`
    rows, and `receipt_readings` / `statement_readings` rows whose outcome is
    not `ok`, older than the retention (default 30 days, set from Settings,
    stored in the database). `ok` readings are kept: they are the receipts'
    history. Reads in `maia-read`; `GET /ai/errors?model&task&kind&page`,
    `GET/PUT /ai/errors/retention`.
  - Today: 2,666 failed `receipt_readings` rows against 244 `ok`, none ever
    deleted.
  - Done when: pruning a DB copy removes only failed attempts and log rows
    past the window; a receipt's current reading and its `ok` history are
    untouched; the models screen figures come from the window.
  - Verify: `cargo test -p maia -p maia-read`; prune on a DB copy, counts
    before/after in the evidence.

- [ ] T09: Desktop Settings › Models & pipelines (status:open)
  - Goal: the page drawn on the design canvas: models (add, edit, enable,
    test, health and cool-down, key set or not), a pipeline per task (routes
    in order, drag to reorder, two-step routes), escalation (mode, misses),
    per-field trust grid, per model its share of failed checks over the
    retention window, and the Errors tab (filter by model, task and kind;
    paged table; retention setting).
  - Verify: vitest + tsc; driven headlessly with stubbed invoke
    (memory: drive-maia-ui-with-stubbed-invoke).

- [ ] T10: Validation and cleanup (status:open)
  - Goal: `cargo test --workspace`, vitest, tsc, `nix build`; the server on a
    DB copy reads 10 receipts through a two-step route and a merge.
    `context/receipts/reading.md` (Which model reads it, checks, saved),
    `reading-state-machine.md`, overview, `nix/module.nix` docs and a decision
    entry in `context-map.md` updated; this plan deleted.

## Risks

- Hot-swapping chains while 16 receipts are being read: swap only the chain,
  never the model set entries that hold slots and health.
- Day-first parsing is wrong for a US receipt (`mm/dd`): use the shop's
  country when it is US; otherwise day first.
- Two-step routes double the local calls; with one slot per host, a batch
  takes about twice as long.

## Open questions

- Answered: quality figures use the retention window (T08). Still open from
  the canvas: picture on by default in a two-step route; which models field
  trust lists.
- Is `vat[].code` + `items[].vat_code` worth the extra tokens for small models,
  or only for VAT pairing? (Assumed yes: it is what they misplace today.)
- Should a model added from the desktop that needs a key show "add key to the
  secrets file" only, or also block being put in a pipeline? (Assumed: shown,
  not blocked; its calls fail as `401` and it is disabled.)
