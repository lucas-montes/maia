# Plan: receipt-reading-pipelines

**Status:** in progress (approved 2026-12-11; canvas: https://claude.ai/artifact/9xpoeCKVX7eNKrHgv7CW3Y). T01–T09 done; T10 next (T06's real-model comparison waits for Ollama).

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

- [x] T06: Two-step routes (status:done; real-model run pending)
  - Goal: a route `ocr → extract`: the OCR model is asked for the receipt's
    text (plain, line by line); the extract model gets that text (and the
    picture, if the route says so) and fills the schema. Both calls are
    `receipt_readings` rows sharing the run, with a new `step` column
    (`ocr`/`extract`/`read`); the OCR text is kept. A failed step fails the
    route and the chain moves on.
  - Done when: glm-ocr → gemma4:e2b and glm-ocr → text model run on 5 saved
    receipts; their checks are compared with gemma4:e2b alone.
  - Verify: `cargo test -p maia` (fake models); real run on a DB copy.
  - Evidence (2026-12-11): `ai`: `ask_plain` (no response format) for
    Gemini and OpenAI, `ModelChain::transcribe_image_observed` and
    `extract_from_text_observed`, the chain reading an answer as JSON or as
    text (`run_reading`). Server: `read_pipeline` / `read_two_step` in
    `handlers/receipt_ocr.rs`, `receipt_readings::record_parts` with `Step`,
    migration v32 (`step`, guarded: the tests run the latest twice),
    `Ai::can_run` for upload, re-read and escalation. HTTP test
    `a_two_step_route_transcribes_then_fills_the_schema`: the OCR model gets
    no schema, the second gets the transcript and the picture, the date comes
    out cleaned, both rows share the run (`ocr` 0, `extract` 1). `cargo test -p
    maia --lib`: 426 passed; `-p ai`: 21 passed. Not done: the run on 5 saved
    receipts with glm-ocr; Ollama was not running (port 11434 closed, service
    inactive). Moved to T10.

- [x] T07: Merge readings by per-field trust (status:done; Compare in T09)
  - Goal: field groups (shop: merchant/brand/tax/address…; date; totals and
    payment; VAT; lines). When a run has several `ok` readings (read-each,
    escalation), the current reading takes each group from the most trusted
    model whose value passes its checks; without trust set, today's rule (most
    complete) applies. The reading records which model gave each group;
    Compare shows it.
  - Boundaries: never over a correction; lines are one group (not merged line
    by line).
  - Verify: `cargo test -p maia`; vitest for Compare.
  - Evidence (2026-12-11): `receipt_merge.rs` (`merge`, `Merged::needed`);
    `receipt_readings::candidates` (each model's latest `ok` reading,
    cleaned again) and `record_merge` (a `merged` row, sources in
    `raw_text`); `handlers/receipt_ocr.rs` `merged_reading` in `answered`
    (never over a correction). Model id `merged` refused in Settings. Unit
    tests: no trust, most trusted with a value, a failing value passed over,
    an empty group not taken. HTTP test `readings_are_merged_by_field_trust`:
    `a` reads an impossible date, escalation asks `b`, trust takes the date
    from `b` and the lines from `a`; the merge is current. `cargo test -p maia
    --lib`: 431 passed. The run happens on every answer (upload, re-read,
    escalation, read-each), not only within one run. Compare showing which
    model gave each group is desktop work, moved to T09.

- [x] T08: Error log with retention (status:done)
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
  - Evidence (2026-12-11): `model_errors.rs` (v33): rows from
    `receipt_readings::record_parts` (failed calls, cleaning fixes, failed
    checks), `statement_readings::record` (failed calls, check notes) and
    matching's assist (failed calls); task = pipeline key. Retention in
    `ai_settings.error_retention_days`; prune at start and daily; `GET
    /ai/errors`, `GET/PUT /ai/errors/retention` (in `handlers/ai_setup.rs`,
    loopback only, not `maia-read`: nothing else reads it). Tests: prune keeps
    `ok` readings however old, filters and pages, counts ignore the filter;
    the merge HTTP test reads `a`'s date check and `b`'s failures by task.
    `cargo test -p maia --lib`: 433 passed. DB copy (live, 2026-12-11) at v33:
    the start-up prune with 30 days deleted nothing (all 2,666 failed attempts
    are from the last 3 days); `PUT retention {days: 1}` deleted 1,648 failed
    attempts, kept 1,018 newer ones and all 244 `ok` readings; no current
    reading left pointing at a deleted row. The models screen figures are the
    desktop's (T09), from `/ai/errors`.

- [x] T09: Desktop Settings › Models & pipelines (status:done)
  - Goal: the page drawn on the design canvas: models (add, edit, enable,
    test, health and cool-down, key set or not), a pipeline per task (routes
    in order, reorder, two-step routes), escalation (mode, misses), per-field
    trust grid, per model its share of failed checks over the retention
    window, and the Errors tab (filter by model, task and kind; paged table;
    retention setting). Also from T07: Compare shows a `merged` reading's
    sources (which model gave each group, from its `rawText`).
  - Verify: vitest + tsc; driven headlessly with stubbed invoke
    (memory: drive-maia-ui-with-stubbed-invoke).
  - Evidence (2026-12-12): `views/settings/models.ts` (four tabs),
    `lib/aiSetup.ts` (calls and pure helpers), `mergeSources` in
    `lib/receiptCompare.ts`; server `model_errors::figures` added to `GET
    /ai/models` (`figures`, `retentionDays`). The Tauri proxy
    `matching_request` allows `/ai/` and `PATCH` and reads a `204` as null;
    the config-based `test_model` command, `ocrEnabled` and the desktop's `ai`
    dependency are gone. `pnpm` vitest 367 passed (new: `aiSetup.test.ts`,
    models status/keys, `mergeSources`), tsc clean, `vite build` ok; `cargo
    test -p maia --lib` 434 passed (new `figures_count_the_window_per_model`);
    `maia-ui` 23 passed. Driven headless at 1440 and 1060 px (stubbed
    invoke): moving a route sends the reordered `PUT`, a two-step route is
    added from the editor, field trust saves the reordered groups, the model
    form opens filled, Errors pages (21–40 of 57) and filters by kind; no
    overflow outside the tables' scroll boxes. Not as drawn: routes move with
    ↑/↓ rather than by dragging (WebKitGTK drag and drop is unreliable), and
    reading again (mode, misses) is shown with its Nix option, not edited:
    it is still `services.maia.receiptOcr` (open question below).

- [ ] T10: Validation and cleanup (status:open)
  - Goal: `cargo test --workspace`, vitest, tsc, `nix build`; the server on a
    DB copy reads 10 receipts through a two-step route and a merge.
    Includes T06's comparison: glm-ocr → gemma4:e2b (and → a text model) on 5
    saved receipts against gemma4:e2b alone, with Ollama running.
    `context/receipts/reading.md` (Which model reads it, checks, saved),
    `reading-state-machine.md`, overview, `nix/module.nix` docs and a decision
    entry in `context-map.md` updated; this plan deleted. Also: `maia-read`'s
    `Config::ocr_enabled` and `receipt_ocr_chain` (config-based, no caller
    left outside its own tests) removed.

## Risks

- Hot-swapping chains while 16 receipts are being read: swap only the chain,
  never the model set entries that hold slots and health.
- Day-first parsing is wrong for a US receipt (`mm/dd`): use the shop's
  country when it is US; otherwise day first.
- Two-step routes double the local calls; with one slot per host, a batch
  takes about twice as long.

## Open questions

- Answered: quality figures use the retention window (T08).
- Built with an assumption (T09), to confirm: a two-step route sends the
  picture to its second step by default; field trust offers every model that
  reads pictures; a model that needs a key and has none is marked ("No key",
  and the Settings line says it cannot be used), not kept out of pipelines.
- Reading again (mode, misses) is still set in Nix (`services.maia.receiptOcr`)
  and only shown on the page; the canvas drew it editable. Moving it into
  `ai_settings` means the handlers read it per request instead of from
  `state.config`. Wanted?
- Is `vat[].code` + `items[].vat_code` worth the extra tokens for small models,
  or only for VAT pairing? (Assumed yes: it is what they misplace today.)
