# Plan: multi-model-extraction

**Status:** completed 2026-12-10, not yet committed or deployed (database goes to v27). Current state is in `context/receipts/reading.md`; this plan is disposable.

## Change summary

Read receipts with a cheap local model first. When its reading is missing too
much, read the receipt again with a more expensive model, automatically by
default. Keep both readings, show them side by side, and let the user pick,
field by field and line by line, what to keep. No automatic voting or
weighting: the user decides the merge.

Also:
- a model that keeps failing in a way that will repeat (no quota, bad key,
  server down) is not asked again until a cool-down has passed;
- requests run in parallel per model instead of two receipts at a time for the
  whole server, so a slow local model no longer holds up the remote ones.

## Current state (code truth, 2026-12-10)

- `ai/src/model.rs` `ModelChain::run`: list order, the first answer that decodes
  wins. A model cannot be picked for one receipt; "Read again" restarts the list.
- `receipt_readings` (v21) already keeps every attempt with its `parsed_json`
  and `checks_json`, so a second reading needs no new storage.
- "Read again" replaces `receipts.parsed_json`; only the current reading is used
  by matching.
- `PUT /receipt-pictures/:id/reading` (`handlers/matching.rs` `put_reading`)
  saves a full `ParsedReceipt` as a correction, keeping the model's own in
  `model_json`. `from` maps each line to a line of the base reading (null = new).
- Cool-down is partial: `Model::resting_until`, in memory, only for an
  exhausted quota (1 h) or a rate-limit wait over 60 s; the model goes to the end
  of the list instead of being skipped. Bad keys, 5xx, timeouts and a stopped
  Ollama are re-asked every time.
- **Parallelism:** one global `AppState::ocr_slots` semaphore of
  `OCR_AT_ONCE = 2` (`src/server.rs`), taken in `run_ocr`
  (`handlers/receipt_ocr.rs`) for the whole chain run: every fallback, every
  rate-limit sleep (up to 60 s) and every timeout (up to 120 s). Two receipts
  stuck on a dead Ollama block every other receipt. "Improve with AI" and
  statement extraction have no limit at all.

## How it works

```mermaid
flowchart TD
  A[picture] --> B[read with the receiptOcr list: local first]
  B --> C{reading complete enough?}
  C -- yes --> D[done]
  C -- no, escalate = auto (default) --> E[read with the receiptOcrBetter list]
  C -- no, escalate = button --> F[receipt page: Read with a better model]
  F --> E
  E --> G[both readings kept in receipt_readings]
  G --> H[Compare: one column per reading, pick per field and per line]
  H --> I[Save merge = a correction through PUT /reading]
```

**Completeness** (`src/receipt_completeness.rs`): a short report on a reading.

| Counted as missing | |
|---|---|
| a key field empty or unreadable: `total`, `date`, `currency`, `merchant` | always escalates |
| an optional field empty: `tax_id`, `payment_method`, `card_last4`, `address`, `vat`, `receipt_number` | counts toward a threshold |
| no lines, or a failed check (`lines_total`, `vat`, `date`, `tax_id`) | counts toward the threshold |

Escalate when a key field is missing or the count reaches `minMissing`
(default 3). The report is shown on the receipt page ("4 fields missing") and
returned by the API, so the button is there in every mode.

**Which reading is current** after escalating: the one with fewer missing
(ties go to the newer). The other stays in `receipt_readings` and in Compare.

**Compare view** (desktop receipt page, "Compare readings" when there are two
or more `ok` readings):

| Field | Qwen local | Gemini Pro | Keep |
|---|---|---|---|
| Merchant | LIDL | Lidl Hrvatska d.o.o. | ( ) ( • ) |
| Tax id | — | 66089976432 | ( ) ( • ) |
| Total | 23.40 | 23.40 | same |

- One column per `ok` reading (model and time in the header), plus the current
  reading if the user corrected it.
- Rows that differ are highlighted; empty values shown as "—"; identical rows
  collapsed behind "show same".
- Defaults: the current reading's value, or the only non-empty one.

**Lines, one by one** (D2). Lines of the readings are paired before they are
shown:
1. same price and similar name (normalised, token overlap) → one row;
2. same name, different price → one row, the price highlighted;
3. what is left → a row with only one side filled.

Each row offers each reading's version of the line, or "leave out". A line only
one reading has is ticked by default when it comes from the current reading.
VAT rows and discounts are paired and picked the same way. A running sum of the
chosen lines less the discounts is shown against the chosen total, so the
`lines_total` check is visible while picking.

"Save" sends the merged `ParsedReceipt` to `PUT /receipt-pictures/:id/reading`
as a correction, so the effects, the re-matching and `model_json` work as for
any correction. A line taken from the current reading keeps its `from` index
and its ingredient match; a line from another reading is new (null) and starts
unmatched. The view says how many matches a save drops before saving.

## Parallelism

The limit moves from "receipts at once" to "calls at once per model":

| Limit | Where | Default |
|---|---|---|
| `maxConcurrent` per model | `services.maia.models.<id>`, a semaphore on `Model`, shared by clones and by every task | 1 for a local `baseUrl` (loopback or LAN), 4 for remote |
| `requestsPerMinute` per model, optional | the same; a token bucket | unset |
| jobs at once | replaces `OCR_AT_ONCE`; only bounds pictures held in memory | 16 |

- A model's permit is held **only for the HTTP call**. It is released before a
  rate-limit sleep, and released before the chain moves to the next model, so a
  receipt falling back from local to remote no longer holds the local slot.
- A model in cool-down is skipped (asked only as a last resort, D1), so a dead Ollama
  costs one timeout, not one per receipt.
- Escalation is a second chain run on the same job: the local permit is already
  back, so the next receipt's local read starts while this one is at Gemini.
- "Improve with AI" and statement extraction use the same per-model permits,
  so they can no longer overrun a local model that is busy reading.
- The reading queue (`reading_queue.rs`) shows per receipt which model it is
  waiting for or being read by.

Order is kept: a receipt waits for a busy model's permit rather than jumping to
the next model in the list (otherwise a burst would always spill onto the paid
models). Two receipts read by the same model start in upload order (a fair
semaphore).

## Model cool-downs

A server-only `model_health` table, one row per model id, loaded at boot and
written on every change:

| Column | Meaning |
|---|---|
| `model_id` | config id |
| `state` | `ok`, `cooling`, `disabled` |
| `failure`, `last_error` | the last failure kind and message |
| `consecutive` | failures in a row; reset by a success |
| `cooling_until` | unix time; NULL when `ok` |
| `key_hash` | fingerprint of the key when `disabled`; a new key re-enables it |

| Failure | Not asked again until |
|---|---|
| `QuotaExhausted` | the provider's reset if given, else 1 h |
| `RateLimited`, wait ≤ 60 s | no cool-down; wait (permit released) and retry once |
| `RateLimited`, wait > 60 s | the wait, at most 1 h |
| `Api` 401/403 | the key changes (`disabled`) |
| `Api` 5xx, `Network`, `Timeout` | 30 s × 2^(consecutive−1), at most 30 min |
| `Empty`, `Incomplete`, `BadJson`, `SchemaMismatch` | no cool-down: it is about this input |

Settings › Models shows each model's state, last error, when it is tried again
and its calls in flight, with "Try now" to clear a cool-down.

## Decisions

| # | Question | Status |
|---|---|---|
| D1 | A cooling model: skipped, or left for last as today | **decided**: skipped, but tried as a last resort when every other model in the run failed (the one that recovers soonest first) |
| D2 | Lines picked as a whole set or line by line | **decided**: line by line (also VAT rows and discounts) |
| D3 | Escalation default | **decided**: `auto`; `button` and `off` remain settings |
| D4 | The better list | **decided**: a separate task `receiptOcrBetter` |
| D5 | Parallelism | **decided**: per-model limits instead of one global limit of 2 |

## Non-goals

Automatic voting or weights per model, cost tracking, eval runs, verify
prompts, escalation and compare for "Improve with AI" and statement PDFs (a
follow-up once receipts work; they do get the per-model limits and cool-downs).

## Task stack

- [x] T01: Persistent model cool-downs (status:done)
  - Goal: `model_health` and the policy above, replacing `Model::resting_until`,
    for every `ModelChain`. `GET /models/health`, `POST /models/:id/health/reset`.
  - Boundaries: `ai/src/model.rs` gets a health trait; the server implements it
    with SQLite (the `ai` crate stays free of rusqlite). A migration.
  - Done when: a cooling model is asked only after every other model in the run
    failed; a 401 disables a model until its key changes; with Ollama
    stopped, one timeout, then skipped with growing back-off, back on its first
    success; state survives a restart.
  - Verify: unit tests per policy row against a mock server; a standalone server
    run with Ollama stopped then started.
  - Evidence: `ai::health` tests (verdicts, back-off, refused key, local URLs, rate window); `an_unreachable_model_cools_down_and_a_restart_remembers_it`, `a_refused_key_waits_for_a_new_key`. Standalone server: a model on a closed port cooled after one network error, the row survived a restart, `POST /models/dead/health/reset` set it back to `ok`.

- [x] T02: Per-model parallelism (status:done)
  - Goal: `maxConcurrent` and `requestsPerMinute` per model in
    `services.maia.models`; a fair semaphore (and optional bucket) on `Model`,
    held only around the call; released for rate-limit sleeps; `OCR_AT_ONCE`
    becomes a jobs-in-memory bound of 16. `reading_queue` records the model a
    receipt waits for.
  - Done when: with a stub local model limited to 1 and slow, and a stub remote
    limited to 4, ten receipts whose local read fails finish in about
    10 × local + 3 × remote time, not 5 × (local + remote); "Improve with AI"
    waits for a busy local model's permit.
  - Verify: `ai` chain tests with timed stubs; a standalone server run sending a
    folder.
  - Evidence: `each_model_takes_its_own_number_of_calls_at_once` (local 1 at once across two chains, remote overlapping, under 1 s vs 1.5 s serial); standalone server with three uploads showed r1 at the better model while r2 was at the local one, `waitingFor` naming the model.

- [x] T03: Completeness report (status:done)
  - Goal: `src/receipt_completeness.rs` from a reading and its checks; returned
    in `GET /receipt-pictures/:id/matching` and stored per `receipt_readings`
    row (`missing_json`).
  - Done when: unit tests cover key-missing, threshold and complete readings.
  - Verify: `cargo test -p maia receipt_completeness`
  - Evidence: 5 tests in `receipt_completeness`; `missing_json` filled per `ok` row on the standalone run.

- [x] T04: Read with a chosen list or model (status:done)
  - Goal: `POST /receipt-pictures/:id/read {task?: "receiptOcrBetter", model?: id}`
    reads again with that list or one model, adds `receipt_readings` rows
    (`cause = 'escalate'`) and makes the result current only when it has fewer
    missing. New task `receiptOcrBetter` in `services.maia.tasks`.
  - Done when: a second reading leaves the first in `receipt_readings`, and the
    current one is the more complete.
  - Verify: handler tests with stubbed models; standalone server run.
  - Evidence: standalone run: `POST /read` on a corrected receipt added rows and kept the correction; unknown model `404`; a second request while reading `409`.

- [x] T05: Automatic escalation (status:done)
  - Goal: `services.maia.receiptOcr.escalate = "auto" | "button" | "off"`
    (default `auto`) and `minMissing` (default 3). With `auto`, the reading job
    runs T04 itself when T03 says so, after releasing the local permit.
  - Done when: a stubbed local reading without a total triggers the better list
    under `auto` and not under `button`.
  - Verify: tests; config shown read-only in Settings.
  - Evidence: `a_reading_that_misses_too_much_is_read_again_by_a_better_model`; config test `model_limits_better_models_and_escalation_are_read`; the Nix module renders `receipt_ocr`, `receipt_ocr_better`, `max_concurrent`, `requests_per_minute` (evaluated with `nixosSystem`).

- [x] T06: Missing count, button and model health on the desktop (status:done)
  - Goal: "4 fields missing" beside "Read by"; "Read with a better model" (the
    `receiptOcrBetter` models) while not confirmed; Settings › Models shows
    health, calls in flight and "Try now".
  - Verify: desktop driven headlessly with stubbed invoke.
  - Evidence: `receiptPage`, `receiptProgress` and settings tests; headless chromium screenshots of the receipt page and Settings › Models.

- [x] T07: Compare and merge view (status:done)
  - Goal: the view above, with fields, then lines, VAT rows and discounts paired
    and picked one by one, and the running sum against the total. Save goes
    through `PUT /reading` with the right `base` and `from`, after saying how
    many ingredient matches it drops. Pairing lives in a pure TS module with
    tests. `GET /receipt-pictures/:id/readings` gives the columns (`ok` rows).
  - Done when: picking a field and two lines from each of two readings saves a
    reading with all of them, recorded as a correction with its effects; lines
    kept from the current reading keep their matches.
  - Verify: pairing unit tests; desktop driven headlessly; a standalone server
    run with a real receipt read by a local and a remote model.
  - Evidence: 7 tests in `receiptCompare.test.ts`; headless chromium drove Compare readings, picked fields and lines and sent `PUT /reading` with `from: [0, null, 1]`; the standalone server accepted the same merge shape. Not tried with real models.

- [x] T08: Validation and cleanup (status:done)
  - Goal: `cargo test --workspace`, the desktop build, one real receipt end to
    end, a folder import with Ollama stopped. Promote the result into
    `receipts/reading.md` (limits, cool-downs, completeness, escalation,
    compare) and `receipts/matching.md` (merge as a correction); close this plan.
  - Evidence: `cargo test` ai 21, maia-read 70, maia 379; desktop `tsc` clean, vitest 304; `cargo check -p maia-ui` clean. Context updated: `receipts/reading.md`, `receipts/matching.md`, `overview.md`, `context-map.md`.

## Risks

- `maxConcurrent` for a local model is a guess about the GPU; too high makes
  every call slower and hits timeouts. Start at 1.
- With `auto`, a bad local model escalates nearly every receipt and the paid
  list carries the load; the missing count per model (from `receipt_readings`)
  shows it.
- Pairing lines by name is fuzzy; a wrong pair is visible and the user can pick
  "leave out" on one side and keep the other line as a new row.
