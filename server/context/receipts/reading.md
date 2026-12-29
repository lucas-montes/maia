# Receipts: from picture to linked transaction

How a receipt picture becomes a reading, which model reads it, what is saved
about that, how strategies read it with several models and how readings are compared,
and how the result reaches a statement transaction. The matching rules in
full, with stores, lines and endpoints, are in [matching.md](matching.md).

## The steps

| # | Step | Uses a model? | Code |
|---|---|---|---|
| 1 | The picture is uploaded and stored, the receipt is queued with the strategy that reads new receipts (`Read`) and `receipt.uploaded` is published, in one transaction (`202`) | no | `handlers/receipt_ocr.rs` `upload_receipt_picture` |
| 2 | The seeded workflow "Read new receipts" wakes on the event; its step `read_receipt` runs the strategy's steps for each receipt, each a model reading the picture into a `ParsedReceipt` | **yes**, the strategy's models | `read_new`, `run_strategy`, `read_route`, `ai/src/model.rs` `ModelChain` |
| 3 | Each answer becomes current when it is better; an `untilComplete` strategy reads on while the current reading misses too much | through step 2 | `answered`, `ai_setup::stops`, `src/receipt_completeness.rs` |
| 4 | Rules find the store, then the transaction, then price the lines | no | `matching/mod.rs` `run` |
| 5 | Step 4 runs again for every read receipt after each statement import | no | `handlers/statements.rs` → `matching::run_all` |
| 6 | "Improve with AI", on demand: proposals for what is still open | **yes**, task `receipt_matching` | `matching/assist.rs` |
| 7 | Compare, on demand: the user fixes the final beside one model reading, field by field, line by line, or as JSON | no | desktop `lib/receiptCompare.ts`, saved through `PUT /reading` |

Automatic matching never calls a model. A model only reads the picture, or
makes proposals the user has to accept.

**The queue.** Uploads are accepted once the picture is on disk and the row and
its state are stored together: the phone deletes its copy on `202`. One sent
again while it is read, corrected or confirmed is accepted and kept as it is; a
lost picture is put back.

**Reading on arrival is a workflow** (v44, `READ_NEW_RECEIPTS`,
`workflows/steps.rs` `ReadNew`). "Read new receipts" (seeded, on, trigger
`receipt.uploaded`, step `read_receipt`, no settings) reads the receipts its
events name that are still `queued`, with the strategy each was queued with;
Run now reads every `queued` one. Inside a run each receipt is its own read,
as before, so they go at once as far as the slots allow; an upload that
comes while a run goes waits for the next run (one run per workflow). Its
cursor started at v44, so no upload is missed before the engine first looks.
Turned off, an upload stores the picture and leaves the receipt unread
(`upload_status` 2, no `document_reads` row, answer `"uploaded"`, no strategy
needed): "Read what is left" or Read ▾ reads it later. Read ▾, Read again and
the startup resume stay direct calls, recorded as ended runs of the same
workflow with trigger `read` or `resume` (`workflows::record`); the engine
never tries those again nor counts them as its last run. One read per
receipt at a time, whoever starts it: each takes the receipt's place in
`reading_queue` first (`ReadingQueue::claim`) and leaves one another read
holds. The run's step says how each ended ("2 receipts read: 1 settled, 1
to review, 0 failed").

Up to 16 receipts are worked on at
a time (`AppState::ocr_slots`), which only bounds the pictures held in memory;
how many calls go to each model is that model's own limit (below). The picture
is read from disk when its turn comes. Every step is a move of the reading state
machine ([../reading-state-machine.md](../reading-state-machine.md)). At startup,
receipts in a busy state carry on with their strategy from the steps they had
not done (`resume_unfinished`, `Restart`, `document_reads.steps_done`), because
their jobs died with the last process. `reading_queue.rs` keeps the order in memory, with the model each
receipt waits for or is being read by, so the desktop list can show "By local"
or "Waiting for gemini-pro" (`GET /receipt-pictures/progress`: `reading[].model`,
`waitingFor`).

**Sending a folder.** The desktop's "Import folder"
(`desktop/src-tauri/src/receipt_folder.rs`) takes every picture in a folder
and its subfolders, without hidden files and links. It leaves out empty files,
files over the server's 20 MB limit, and pictures byte-identical to a live
receipt's or to another in the folder: a second copy of a receipt would stop
both from being linked automatically. It asks before sending, then sends one
picture per request. "Import receipts" and the phone do not check for
duplicates.

## Which model reads it

**Configuration** (migration v30, v35; `maia_read::ai_setup`, `src/ai_setup.rs`).
The database holds what runs: `ai_models` (id, `provider`: `gemini`, `openai`
for any compatible server such as Ollama, `openrouter`; `model`, `base_url`,
`vision`, `max_concurrent`, `requests_per_minute`, `enabled`, `origin` `nix` or
`user`); `ai_strategies` and `ai_strategy_steps` (below), which read receipts
and statements; `ai_routes`, the routes of the one task still run as a
pipeline, `receipt_matching`; `ai_field_trust`, the trust per field group (see
Merging by field trust); and `ai_settings` small values (`pipelines_seeded`,
`error_retention_days`, `receipt_min_missing`, `local_unload_after_secs`,
`receipt_strategy`, `statement_strategy`).

A **route** is one `model_id`, or an `ocr_model_id` that transcribes first and
a `model_id` that fills the schema, with or without the picture.

- **Seeding.** At start (`AppState::new` → `ai_setup::seed`) every model in
  `services.maia.models` that the database lacks is added (`origin = nix`); a
  model already there is never overwritten. Nothing else comes from Nix:
  strategies, the matching routes, field trust and the error retention are set
  only from the desktop's AI pages.
- **Keys** stay in the secrets file under `models.<id>`, for any model id.
- **What runs** is one `ai_setup::Ai`: the enabled models built once as an
  `ai::ModelSet` (`model_health::model_set`), so a model's health and call
  slots are shared by every strategy and task. Handlers take it with
  `state.ai()` or `state.chain(task)`. `AppState::reload_ai` builds it again
  from the database without a restart; models whose specs did not change are
  kept with their slots and health, and work under way keeps the setup it took.
  A one-model step is a chain of one (`ModelChain`). A two-step route
  (`read_route`, `read_two_step`): the OCR model gets the picture and
  `TRANSCRIBE_INSTRUCTION` with no schema and answers plain text; the second
  model gets that text after the receipt instruction (and the picture, when
  `with_picture`), and fills the schema. Its answer is cleaned like any
  reading. A failed transcript ends the step. `Ai::runnable` counts a route
  whose models are running and read pictures where they must;
  `Ai::can_run(strategy)` is true when one of its steps is runnable.
- **Changing them** (`handlers/ai_setup.rs`, from this computer only: a
  model's address decides where its key is sent). Each change is applied at
  once (`reload_ai`).
  - `GET /ai/models`: each model, `keySet` (never the key), the tasks it is
    used for (`tasks`: a step of a receipt or statement strategy counts as
    `receiptOcr` or `statementExtraction`), the `strategies` it is in, its
    `figures` over the error retention window (calls, usable, usable with a
    failed check, cleaned, average time; `model_errors::figures`, merges left
    out), `secretsFile` and `retentionDays`. `POST` adds one (`origin = user`;
    `409` when the id exists); `PATCH /ai/models/:id` changes the fields sent
    (`null` clears one; taking vision from a model a receipt strategy reads
    pictures with is `409`); `DELETE` is `409` while a strategy or route uses
    it, naming them, and takes its field trust with it. `POST
    /ai/models/:id/test` sends one tiny structured request.
  - `GET /ai/strategies` (each with `available`, and `automatic`), `POST
    /ai/strategies {kind, name, logic, steps}` (`201 {id}`), `PUT
    /ai/strategies/:id {name, logic, steps}`, `DELETE /ai/strategies/:id`
    (`409` for the automatic one), `PUT /ai/automatic {receipt, statement}`.
  - `GET /ai/pipelines`, `GET/PUT /ai/pipelines/receiptMatching {routes}`; any
    other task is `400` ("done by strategies").
  - `GET/PUT /ai/trust/:task {groups: {shop|date|totals|vat|lines: [ids]}}`.
  - `GET/PUT /ai/reading {minMissing}`: when a reading is incomplete (below).
  - `GET/PUT /ai/local {unloadAfterSecs}` (below).
  - `GET /ai/errors?model&task&kind&field&page&perPage`: the error log
    (below); `GET/PUT /ai/errors/retention {days}` (1–365; a change prunes at
    once and returns what it deleted).
  - `GET /ai/budget`, `PUT /ai/services/:service`: the day's cloud calls and
    limits ([below](#the-days-cloud-budget)).
- The desktop edits all of it in the sidebar's **AI** group
  (`desktop/src/views/ai/`: `index.ts` the pages, `models.ts` the four of
  models, `cloudCalls.ts` the cloud calls a day; `lib/aiSetup.ts`; through
  the `matching_request` proxy, which allows `/ai/` and `PATCH`):
  **Strategies** (Receipts,
  Statements: each kind's strategies, a form to add or change one with its
  steps in the route editor, the strategy that reads new documents, and for
  receipts what incomplete means; Match receipts: its routes, saved at once),
  **Scheduled reading** (the workflow "Read what is left", [below](#scheduled-reading)), **Models** (each model's service, key, health
  and figures; add, change, turn off, test, delete in a form; the local
  models' unload pause), **Field trust** (`receipt_ocr`'s groups, saved
  together) and **Model errors** (filters, paged log, retention). Settings has
  no AI section.

| What | Used for | With nothing usable |
|---|---|---|
| receipt strategies | reading pictures; only `vision = true` models (and a two-step route's text model only when it is not sent the picture) | upload and "Read again" answer `503` |
| statement strategies | Firstrade PDFs ([../statements/pdf-readings.md](../statements/pdf-readings.md)) | a PDF with activity is refused ("no strategy reads statements"); one without needs no model |
| `receipt_matching` routes | "Improve with AI" | that button answers `503`; the rules still run |

**Selection is list order.** `ModelChain::run` asks the models that are
available in list order and stops at the first usable answer. A model that is
cooling down is asked only after every other model in the run failed (the one
back soonest first, a refused key last). A strategy's step is a run of one
model, so the strategy itself skips a step whose model is resting (`Ai::rested`;
not for Read ▾, which asks all the same): a rest of a minute or less is waited
out, a longer one skips the step. It moves on to the
next model after:
- an API or network error (key, quota, 5xx), or a timeout (90 s for Gemini,
  120 s for OpenAI-compatible servers);
- an answer that is empty, not JSON, or does not fit `ParsedReceipt`.

An OpenAI-compatible server that answers `400` to `json_schema` is retried
once with `json_object` and the schema in the prompt, as part of the same
attempt. "Usable" means it fits the schema, not that it is right; whether it is
complete enough is step 3.

**Calls at once** (`ai::model`, `Shared`). Each model has a fair semaphore of
`maxConcurrent` slots (default 1 when `baseUrl` is on this machine or the local
network, `ai::health::is_local`; 4 otherwise) and, with `requestsPerMinute`, a
sliding 60 s window. A call holds a slot only while the request runs: not while
waiting out a rate limit, not while the next model is asked. So while one
receipt is at the remote model, the next one is read locally. A busy model is
waited for, not skipped: a burst never spills onto the paid models.

**One local server, one call at a time** (`ai::model`, `share_hosts`). Models
whose `baseUrl` is on this machine or the local network and on the same
`scheme://host:port` share one more set of slots, as many as the most any of
them takes (1 unless `maxConcurrent` says more). So two Ollama models are
never asked at once, and Ollama never loads both side by side. Ollama itself
runs with one model loaded, one request at a time, an 8k context and a q8 KV
cache (`~/Projects/fyah/flake.nix`, `ollamaEnv`): a request for another model
waits for the swap instead of running out of memory.

**Unloading an idle local model** (`ai::model`, `Unload`). A model with
`provider: openai` whose `baseUrl` is local counts the calls waiting for it or
running on it. When the last one ends and none comes within the pause, the
server sends `POST {scheme://host:port}/api/generate {"model": <model>,
"keep_alive": 0}`, holding one of the model's slots so a new call waits rather
than races it. So a batch keeps the model loaded and it leaves Ollama's memory
once the batch is over. A server without that endpoint (llama.cpp, vLLM)
answers 404, logged at debug. Remote models are never unloaded.

The pause is `ai_settings.local_unload_after_secs` (default 5 s, 0 to 3600; 0
never unloads), `GET/PUT /ai/local {unloadAfterSecs}`, set under AI › Models ›
Local models and applied at once
(`Setup.local`, `ModelSet::unload_idle_after`). 5 s is long enough for one
receipt's next step to ask the model again.

**Cool-downs** (`ai/src/health.rs`, table `model_health` since v27, written by
`src/model_health.rs`). One row per model id, loaded at boot and written on
every change, so a restart remembers it.

| Failure | Not asked in turn until |
|---|---|
| quota or credit used up (`402`, a per-day `429`) | 1 hour |
| rate limit asking to wait over 60 s | that wait, at most 1 hour |
| rate limit of 60 s or less | no cool-down: reading a picture waits it out (slot released) and asks the same model once more; text tasks move on at once |
| `401`, `403` | `disabled` until the key changes (the row keeps a fingerprint of the refused key, never the key) |
| `5xx`, `404`, `408`, network error, timeout | 30 s, doubling with each failure in a row, at most 30 min |
| `400`, empty, incomplete, bad JSON, schema mismatch | no cool-down: about this input. Any answer resets the model to `ok` |

`GET /models/health` lists each model's state, last error, `coolingUntil`, calls
in flight and limits; `POST /models/:id/health/reset` is "Try now". The desktop
shows both under AI › Models.

## Strategies

A **strategy** (`ai_strategies`, v35) is a named list of steps for one kind of
document, `receipt` or `statement`, and a **logic** for running them. Each step
(`ai_strategy_steps`) is a route (above). Names are unique per kind.

| Logic | Runs | Stops |
|---|---|---|
| `first` (First usable answer) | the steps in order, those whose models are ready first, then the cooling ones | after the first step that answers |
| `untilComplete` (Until complete) | the same order | once the current reading is not incomplete (below) |
| `every` (Every step) | every step, in list order | never: every answer is kept to compare |

Each step's answer is a `receipt_readings` row and may become current at once
(below), so a later step of `untilComplete` or `every` competes with the best
so far. A local model is unloaded once the steps that use it are done
(Unloading an idle local model, above).

**Which strategy.** One strategy per kind reads new documents (`ai_settings`
`receipt_strategy`, `statement_strategy`; `PUT /ai/automatic`; AI ›
Strategies › New receipts; the first added becomes it).
Uploads, `POST /receipt-pictures/:id/parse` (the list's Read on a receipt not
read yet) and a restart without a stored strategy use it. Any other read names
one: `POST /receipt-pictures/read {ids, strategy?}` (`read_receipts`) reads
many receipts, `202 {accepted, refused: [{id, error}], strategy}`; `404` for an
unknown strategy, `503` when none of its steps can run. Receipts being read or
confirmed come back in `refused` with why. The batch runs step by step: one
step's model reads every receipt before the next step starts, so a local
server loads each model once. The desktop's **Read ▾** (the receipt page, the
list's ticked bar, the statement's readings) opens a menu of the kind's
strategies from `GET /ai/strategies`: each with its logic, the usual one
marked, the models of it resting now (`GET /models/health`), and one that
cannot run greyed out with why (`desktop/src/ui/menu.ts`,
`views/receipts/data.ts` `pickStrategy`, `readWithStrategy`).

**Incomplete** (`src/receipt_completeness.rs`). A reading misses a *key
field* when `merchant` is empty, `date` cannot be read or is before 2000, `total` is 0, or
`currency` is not three letters. Otherwise it counts empty `tax_id`,
`payment_method`, `address`, `receipt_number`, `vat`, no lines, `card_last4` on
a card payment, and every failed check. It is *incomplete* when a key field is
missing or the count reaches `minMissing` (`ai_settings.receipt_min_missing`,
default 3, 1–50; `GET/PUT /ai/reading {minMissing}`, applied at once). The
receipt page says what is missing and, with more than one strategy, that
another may read more.

**Which reading is current** (`answered`, `machine::keeps`): a first reading
always; a later one only when it misses fewer key fields, or as many and fewer
things in all, and never over a correction. A confirmed receipt is Locked and
is not read at all. Every answer stays in `receipt_readings` either way;
`document_reads.current_reading_id` names the current one (`corrected` after a
correction). If every step fails, the reading the receipt had stays and the
machine rests on it (Settled or NeedsReview), not Failed.

**From the old pipelines** (v35). The `receipt_ocr` routes became "Usual
models" (`first`), `receipt_ocr_better`'s "Better models" (`first`); with more
than one usual route, "Every usual model" (`every`). New receipts went to
"Usual, then better models" (`untilComplete`, both lists) when reading again
was `auto` and both lists had routes, else to "Usual models". Statements got
the same from `statement_extraction` and its better list, always with the
until-complete one when both existed. `receipt_ocr_better`'s field trust was
appended to `receipt_ocr`'s, its error log rows renamed, the routes and
`receipt_escalate` deleted.

## The day's cloud budget

Every call to a model that is not on this machine or the local network
(`health::is_local` false) counts against two daily limits
(`ai/src/budget.rs` `ai::Budget`, `src/cloud_budget.rs`), whoever made it:
reading on arrival, Read ▾, the scheduled reading, Improve with AI, retries
and a model's Test (`POST /ai/models/:id/test`). One call is one `ask` of a
model; an OpenAI-style server's `json_object` retry inside it is not counted
again. Local models are never counted.

- **Its service's:** a service is the host of the model's base URL
  (`health::host`: `openrouter.ai`, `generativelanguage.googleapis.com`, each
  OpenAI-style server), one account whose models share the limit.
  `ai_service_limits (service, calls_per_day)` (v38): no row is
  `ai::DEFAULT_SERVICE_CALLS` (20), a `NULL` limit is none, 0 asks none. Set
  on the "Read what is left" page (AI › Scheduled reading), `PUT
  /ai/services/:service {callsPerDay}`.
- **Its model's own:** `ai_models.calls_per_day` (v38), `NULL` (the default)
  none; `callsPerDay` in `POST`/`PATCH /ai/models`, the model form in AI ›
  Models. A call needs room in both.
- Applied at once: `Setup::limits` → `Ai::build` sets them on the budget it
  carries over.
- **Counted** in `ai_call_counts (day, model_id, service, calls)` by the
  server's local date, so a restart carries on; the day ends at local
  midnight. Rows from before v38 have service `''`.
- **Reached:** `Model::spend` refuses before the call: `ModelError::Budget`
  naming the limit (`ai::Spent`), failure `budget_used`, text starting `daily
  cloud budget used up` (`ai::BUDGET_USED`), e.g. `(openrouter.ai: 20 calls a
  day)`. Not a cool-down: health is untouched, so the chain
  moves on to the next model at once and never comes back to it as a last
  resort; another model of another service is still asked. A document whose
  steps all need a used-up model ends `Failed` with that
  error, and the scheduled reading picks it up later. The refusal is an
  attempt like any failed call: a `receipt_readings`/`statement_readings` row
  and a `model_errors` row of kind `budget_used`.
- `GET /ai/budget` reports `{day, total, services: [{service, used, limit,
  set, models: [{id, used, limit}]}]}`: every host a cloud model is
  called at, or was called at today; `set` false is the default 20.
- `GET /ai/models` gives each model its `service` and `local`.

## Scheduled reading

A sweep on top of reading on arrival (the workflow "Read new receipts", above): the seeded
workflow **Read what is left** (`maia_read::workflows::READ_WHAT_IS_LEFT`,
v43; engine in `context/plans/workflows-and-matching.md`). Its steps
`read_receipts` and `read_statements` (`src/workflows/steps.rs`) call
`scheduled_reading::read` once per kind.

- **The workflow:** a daily trigger (the window, `HH:MM` local, default 02:00
  to 06:00, may cross midnight, the same time twice is all day), then
  `read_receipts` and `read_statements`. A step's settings: `strategy` (one of
  its kind; none: nothing read) and `triesPerDocument` (1–20, default 3).
  Saving refuses a strategy of the other kind or one that does not exist
  (`400 steps[i].settings.strategy …`, `Step::check`); `GET /workflow-steps`
  gives each step's strategies as `enum` and `enumTitles`. A strategy a
  workflow step reads with cannot be deleted (`409`). It is on when a strategy
  was chosen before v43, which copied the window, the strategies and the tries
  from `ai_settings` and removed those keys.
- **What it reads:** receipts that are live, not confirmed and have a picture;
  Firstrade statement files (one statement id per `source_hash`) whose final
  the user did not fix (`merged`). Of those, `Failed`, `NeedsReview` and never
  read; never busy, `Settled` or `Locked` (`scheduled_reading::eligible`).
- **Once per strategy:** `scheduled_attempts (kind, key, strategy_id,
  fingerprint, tries, last_at)` counts each read. A document the strategy
  read as it is now (`Strategy::fingerprint`: logic and steps, not the name)
  is not read again, except one whose last read failed (`Failed`, or with a
  `last_failure` beside an earlier reading), up to the tries; a changed
  strategy starts again. A failed try that met a daily cloud limit or found
  every model resting is taken back (`ReadFailure::not_tried`).
- **A step** reads receipts in batches of 8 through `queue_receipts` and
  `run_strategy` (step by step, as Read ▾), statements one at a time
  (`statement_readings::read_scheduled`), all with cause `scheduled`. Before
  each batch it stops when a run the window started finds it closed
  (`windowClosed`; a run by hand is not stopped), when every step of the
  strategy has a model whose service or own limit is reached
  (`Model::affordable`; `budget`), or when every step waits for a resting
  model (`Ai::all_resting`; `resting`); what was not read is `left`. A read
  that failed counts as `failed`, whatever reading the document keeps. Then
  `matching::run_all` when anything was read.
- **Its summary** (the step's, in `workflow_runs.summary_json`): strategy,
  chosen, read, settled, needsReview, failed, refused, left, `cloudCalls`,
  `stopped`, and `words`, which is also sent as a desktop notification titled
  with the workflow's name when there was anything to read. Runs, retries,
  one at a time and Run now are the engine's (`POST /workflows/:id/run`); the
  window runs once each time it opens, across restarts. The runs of the old
  `scheduled_runs` were copied by v43 (a window run as `daily`, one a restart
  cut short as `cancelled`).
- **Desktop:** AI › Scheduled reading opens the workflow's page
  (`views/workflows.ts`; Edit for the window, the strategies and the tries),
  with **Cloud calls a day** under its runs (`views/ai/cloudCalls.ts`: a row
  per service, today's calls, its models' calls and own limits, its limit
  saved in place). The Overview shows its last run in one line under Waiting
  for you (`maia_read::overview::last_scheduled_run`).

## Merging by field trust

With field trust set (AI › Field trust;
`ai_field_trust`, groups `shop`, `date`, `totals`, `vat`, `lines`), each answer
is merged with the latest `ok` reading of every other model for that receipt
(`receipt_readings::candidates`, cleaned again; transcripts and merges left
out), by `receipt_merge::merge`:
- the **base** is the most complete of them (the first of equals);
- each trusted group comes from the first model of its list whose reading has
  it (a merchant, a date, a total above 0, VAT rows, lines) and passes its
  checks (`shop`: tax_id, website, vat_number; `date`: date; `totals`:
  lines_total; `vat`: vat; `lines`: lines_total, line_prices); with none, the
  base keeps its own;
- `shop` is merchant, brand, tax id and kind, VAT number, address, city,
  postcode, country, branch, website, phone, loyalty; `totals` is total,
  subtotal, currency, payment, card, receipt number; `lines` is the lines and
  the discounts, never mixed line by line.

Trust is `receipt_ocr`'s lists, the same whichever strategy read the receipt. When a
group comes from a reading other than the base, the merge is saved as a
reading of its own (`model_id` `merged`) and is what may become current: it
replaces the current reading unless that one is more complete. Never over a
correction. `parsed_model` reads `merged (by field trust)`.

## Comparing readings

The receipt page's Compare (Read ▾, or "Compare with models" over the final
JSON) loads `GET /receipt-pictures/:id/readings` and puts the **final** (the
current reading, the user's fixes included) beside one model reading, the
newest `ok` one first, another chosen in a list (`desktop/src/views/receipts/compareView.ts`,
`lib/receiptCompare.ts`). A merged reading is named by where its groups came
from, read from its `raw_text` ("Merged: Shop, date from gemini-flash; lines
from gemma", `mergeSources`):
- **Fields** that either has, only those that differ unless asked; each final
  value can be typed, or the model's taken across with ←.
- **Lines, VAT rows and discounts** are paired: lines by price and name
  likeness, VAT by rate, discounts by amount or description. Each differing row
  can take the model's version (or leave it out, as the model did) or keep the
  final's.
- **JSON**: the final as text beside the model's JSON; its lines are paired
  with the base's by the same likeness to build `from`.
- A running sum of the lines kept less the discounts kept, against the total kept.

"Save final" sends the result to `PUT /receipt-pictures/:id/reading` as a
correction, against the final as `base`. A line paired with a line of the
base keeps that line's place in `from`, so its ingredient stays matched; a
line the base did not have is new. The page says how many lines it leaves out.

## What is saved

| What | Where |
|---|---|
| the picture | `receipt_pictures/<id>.<ext>` beside the database, or the archive |
| the extracted JSON | `receipts.parsed_json` |
| what the model read, when the user corrected it | `receipts.model_json`, since migration v23 |
| the model that read it | `receipts.parsed_model`, as `<config id> (<provider model>)`, since migration v18 |
| why the last read failed | `document_reads.last_failure`, since migration v39 ([the state machine](../reading-state-machine.md#why-a-read-failed)); its summary in `receipts.parse_error` |
| why matching failed, until it works again | `receipts.match_error`, since migration v39 |
| every attempt, with the raw answer, timing, tokens and what it missed | `receipt_readings`, since migration v21 (`missing_json` since v27) |
| each model's cool-down | `model_health`, since migration v27 |
| where reading it stands, and which reading is current | `document_reads` (kind `receipt`), since migration v28; `upload_status` and `parse_error` follow it |
| who decided the store and the link | `receipts.store_source`, `receipts.link_source`: `auto`, `ai` or `manual` |
| each change the receipt made | `receipt_effects`, with `before`/`after`, `source`, and `model` for an accepted AI proposal |
| pairs the user undid | `receipt_rejections` |

The model is shown as "Read by" on the desktop's receipt page. The API returns
it as `readBy` in `GET /receipt-pictures/:id/matching` and as `model` in
`GET /receipt-pictures/:id/parse`. The matching page also returns
`issues` (below), `readWith` (`minMissing`, and the
receipt strategies: `id`, `name`, `logic`, `available`, `automatic`) and
`readState` (with `strategyId` and `stepsDone`).

`parsed_json` is the `ParsedReceipt` struct written back out, not the model's
own text: a key the struct does not know is dropped.

## Every attempt: `receipt_readings`

Server-only, migration v21, written by `src/receipt_readings.rs`. One row per
call, whether its answer was used or not; a model asked again after a rate
limit has two. Reading again, with any strategy, adds rows and never
replaces any. `receipts.parsed_json` stays the current reading and the only one
matching uses. Receipts read before v21 have no rows.

| Column | Meaning |
|---|---|
| `run_id`, `position`, `cause` | the step it belongs to (each step of a strategy is a run of its own), its place in that run, and `upload`, `reread`, `resume` or `scheduled` (`escalate` and `each` on rows from before v35) |
| `step` | `read` (one model), or `ocr` / `extract`: the two steps of a two-step route, one run; an `ocr` row keeps the transcript in `raw_text` and has no reading (v32) |
| `model_id` `merged`, `cause` `merge` | a reading made by field trust (`receipt_merge`): `raw_text` holds `{base, groups: {group: {modelId, readingId}}}`, every trusted group's source; no tokens, no picture |
| `model_id`, `provider`, `model` | the config id, the provider, the provider's model name |
| `outcome`, `error` | `ok`, or why the answer was not used: `rate_limited`, `quota_exhausted`, `api_error`, `timeout`, `network_error`, `empty`, `incomplete`, `bad_json`, `schema_mismatch` (the error names the field) |
| `raw_text` | the model's own text, untouched |
| `parsed_json`, `checks_json`, `missing_json` | the reading after cleaning, its checks (plus `cleaned`, below) and its completeness at that moment; `ok` rows only (`missing_json` since v27) |
| `duration_ms` | the whole call, including a `json_object` retry but not the wait for a rate limit or a call slot |
| `input_tokens`, `output_tokens`, `thought_tokens` | as reported by the provider; output includes thinking |
| `prompt_hash`, `schema_hash` | fingerprints of `receipt_ocr::RECEIPT_INSTRUCTION` and the `ParsedReceipt` schema; a new value means the prompt or schema changed |
| `image_bytes`, `image_mime` | the picture that was sent |

The receipt page lists the attempts without their texts.
`GET /receipt-pictures/:id/readings` returns everything. To compare models:

```sql
SELECT model_id, outcome, count(*), avg(duration_ms), avg(output_tokens),
       avg(json_extract(missing_json, '$.count')) AS avg_missing
  FROM receipt_readings GROUP BY model_id, outcome;
```

## Checks

`src/receipt_checks.rs` tests a reading against itself. Each check is `ok`,
`failed` or `skipped` (the receipt does not print what it needs).

| Check | Passes when |
|---|---|
| `lines_total` | the lines make `total`, less the receipt-wide discounts or with them already taken off, to the cent (5 cents for cash) |
| `line_prices` | `quantity × unit_price − discount` is each line's `price`; a `g` or `ml` line may be priced per kg or l |
| `vat` | each `base × rate` is its `amount`, within 3 cents |
| `date` | it can be read, is at most a day ahead and is not before 2000 (old receipts are imported, so age alone is no fault) |
| `tax_id` | an OIB, SIRET or SIREN has a valid check digit |
| `website` | it is one web address (`receipt_normalize::website`), not the street |
| `vat_number` | it is a country prefix and digits, not a VAT rate line |

A failed check counts toward completeness (step 3) and nothing else: it changes
neither the reading nor the matching. On the current reading they are run
again when it is shown, as issues.

## Issues

What is wrong with a receipt or open on it is worked out in one place,
`src/receipt_issues.rs`, and never stored (but `match_error`). `all` answers
`GET /receipt-pictures/progress` (`issues`, by receipt id), `of` answers
`/matching`, so the desktop's list, page, Issue filter and confirm dialog say
the same. Worst first:

| Severity | Codes |
|---|---|
| `blocking` | `merchant`, `date`, `total`, `currency`: a key field missing; nothing can be matched |
| `fault` | `match_failed`: matching raised an error (`match_error`); shop, payment and lines are then not called unknown |
| `wrong` | a failed check, by its name; `date` also when it is over a day after the picture came in. Age alone is no fault |
| `open` | `store`, `transaction` (never for cash), `lines` (`count`) |
| `info` | `not_read` (`fields`): optional fields left empty. Asks nothing of the user |

A confirmed receipt keeps only `transaction` and `lines`. How the last read went
is not an issue: it is `last_failure`. The words are the desktop's
(`lib/receiptIssues.ts`); a new code needs its words there.

## What the model is asked, and the cleaning

The model gets `receipt_ocr::RECEIPT_INSTRUCTION` beside the picture (each
`ai::StructuredOutput` type gives its own instruction) and the `ParsedReceipt`
schema, whose descriptions say what each field is and is not. The rules: copy
as printed; a field not printed is null; never put one field's text in another
(the street is not a website, `A 5,50%` is not a VAT number); the **date as
printed**, not converted; the VAT letter of each rate in `vat[].code` and
`items[].vat_code`. Asking for ISO made small models copy the printed digits
into the ISO slots (18.09.2026 became `1809-09-20`). The instruction also names
the local labels (OIB/SIRET, Br.rač./N° ticket, Kartica/CB, PDV/TVA, Osnovica/HT),
says a line's weight or count detail (`0,522 kg x 7,39 EUR/kg`) and its discount
(POPUST, Remise) belong to the product beside them, that lines with no amount are
not items, and asks the model to check that lines and VAT rows add up to the total.
Ollama does not show the schema's descriptions to the model, only its grammar,
so whatever a local model must know is in the instruction.

**The schema each provider gets.** Gemini takes the hand-written dialect
(`nullable`, `format: enum`, `propertyOrdering`) as is. OpenAI-style servers get
it through `ai::schema::to_json_schema`: `nullable` becomes `"type": [T, "null"]`,
`format: enum` and `propertyOrdering` are dropped, properties are sent in
`propertyOrdering` order (`serde_json` `preserve_order`, enabled in `ai`), and every
property is required. Grammar-constrained servers (Ollama, llama.cpp, Nvidia on
OpenRouter) read it literally: before this, a field could not be null (models
wrote `"[null]"`, `"(Not found)"`, a VAT rate as `vat_number`), optional keys
were skipped (on Ollama, VAT rows in 1% of readings, address 2%, receipt number
2%, against 98% address with Gemini on the same receipts), keys came
alphabetically (lines before the shop), and Nvidia refused `format: enum`.

Every usable answer is cleaned (`src/receipt_normalize.rs`, called in
`read_once`) before completeness, the record or the current reading see it:
- `date` read day first (year first when it has four digits; month first for a
  US shop), saved as `YYYY-MM-DDTHH:MM:SS`; an ISO date is kept when its year
  is 2000 to next year; otherwise left as written, and `date` fails.
- `website` kept only as one web address; an address that came in as the
  website moves to an empty `address`; otherwise dropped.
- `vat_number` kept only as prefix + digits; `tax_id` cut to its digits: a
  valid OIB, SIRET or SIREN (also a SIRET followed by more digits) sets
  `tax_id_kind`; one run of 8–14 digits is kept; anything else dropped, and
  the kind with it.
- `card_last4` four digits or the end of a masked number; `country` as ISO 2
  (names mapped); `currency` from a symbol; `postcode` and `phone` need
  digits; `payment_method`, `tax_id_kind`, a line's `unit` must be known values;
  blank, `null` and `N/A` become null.
- a line's `package` (the size of what was bought, apart from the amount
  sold) must read as a size (`matching::text::Package`); a size printed in
  the name fills it in; a weighed line has none (a copy of its weight is
  dropped). A line read as weighed whose name prints that very size at the
  unit price ("CARSKA 1 kg", 1 kg × 2.99 = 2.99) becomes 1 pcs of a 1 kg
  package (`text::line_package`).

The cleaning never invents a value: a package comes from the printed name. What it dropped or moved is the attempt's
`cleaned` check in `receipt_readings.checks_json` (failed, naming each value);
it does not count toward completeness. The model's own text stays in
`raw_text`. Readings saved before this (2026-12-11) are not cleaned: read them
again.

## The error log: `model_errors`

What went wrong with the models, for receipts, statements and matching
(`model_errors.rs`, v33), one row each, with its task (`receipt_ocr`,
`statement_extraction`, `receipt_matching`), model,
`source` (`receipt:<id>`, `statement:<source>`) and reading:
- `kind` an `ai::Failure` (`quota`, `timeout`, `bad_json`…, and
  `budget_used` for a call a daily cloud limit kept from being made): a
  call that failed (`record_parts`, `statement_readings::record`, matching's
  assist);
- `kind` `cleaned`: a value the cleaning dropped or moved, `field`, `seen`
  (what the model wrote) and `detail` (what was done);
- `kind` `check`: a failed check of a reading, `field` its name (a
  statement's are text, no field).
Every receipt reading is logged under `receipt_ocr`, every statement reading
under `statement_extraction`, whatever the strategy. Kept `ai_settings.error_retention_days` (default 30),
then deleted, once at start and daily (the workflow Housekeeping, step `prune_model_errors`), with the
failed attempts (`outcome != 'ok'`) of `receipt_readings` and
`statement_readings`; readings that answered are kept.

## Known gaps

- **Until complete and the current reading compare only completeness.** Two
  readings that miss as much keep the first; the user compares them.
- **A cool-down is per model, not per task.** A model refused for being too
  slow on images also rests for text tasks.
- **"Improve with AI" and statement PDFs** get the shared limits and
  cool-downs; statement PDFs have their own compare, "Improve with AI" none.
- **AI proposals that were not accepted** are not kept.
- **Two-step routes are untested on real models**: no comparison yet of
  glm-ocr → gemma4 against gemma4 alone (Ollama was down when they shipped).
- **A merge uses each model's latest reading, however old**, read with
  whatever prompt it had then; a deleted model's reading can still be the
  base (its trust is gone with it).
- **The OpenAI-dialect schema and the 2026-12-15 instruction are untested on
  real local models** (Ollama was not running). Every key is now written, so a
  long receipt makes a longer answer: watch for `incomplete` (`length`) readings
  and raise Ollama's context length if they appear.
- **The scheduled reading has not run against real models yet**: only stub
  servers in tests (2026-12-18).
- **The cloud budget counts calls, not cost**: a long statement PDF and a
  one-line Test count the same.
- **Built on assumptions to confirm**: a two-step route sends the picture to
  its second step by default; field trust offers every vision model; a model
  that needs a key and has none is marked, not kept out of strategies.

## Where the picture is

`receipts.remote_path` (`receipt_pictures/<id>.<ext>`) is relative to the
**database's** directory, not to `receipt_pictures/`. `archived_path` is the
receipt's archive *folder*, normally absolute, holding `receipt.<ext>`. The
server and the desktop both use `maia_read::receipts::image_file`; do not join
these paths by hand.

## How a receipt reaches a statement transaction

Transactions come only from statements; a receipt is linked to one, never
booked. The receipt and the statement can arrive in either order, because the
rules run after a reading and again after every import. Statement entries
still awaiting review are not transactions yet, so they cannot match.

1. **Gather** (`transactions::nearby`): live expenses posted from 2 days
   before the receipt's day to 8 days after, that are not trades and hold no
   other live receipt. Drafts are then left out. If the reading's date does
   not parse, the day the receipt row was created is used.
2. **Test** (`evaluate`). A transaction *passes* when all three hold:
   - the same currency, and the amount equals the total to the cent;
   - the `dd/mm` in the bank description is within 1 day of the receipt, or,
     without one, it posted from 1 day before to 5 days after;
   - the user has not undone this pair.
3. **Decide** (`choose`). It is linked as `auto` only when all of these hold:
   - exactly one transaction passes;
   - the shop's name or the card's last four digits appear in the description,
     or it is the only nearby expense of that amount within 7 days;
   - a cash receipt is not being put on a card payment;
   - no other unlinked receipt passes for the same transaction.
4. **Otherwise suggest.** The receipt page lists up to 15 candidates, best
   first. The score only sorts them: +10 exact amount, +3 shop name, +3 card,
   −0.5 per day apart (10 at most), −0.1 per unit of amount difference (50 at
   most).
5. **Improve with AI**, if asked, sends the model the reading, the same 15
   candidates, the stores, the ingredients and the learned names. A proposal
   with an id that was not in the lists is dropped. Accepting one is saved
   with source `ai` and the model's name.

Once linked to a real transaction, a receipt is not moved by the rules, not
even after a new reading with a different total.

**Reading fields that decide a link:** `total`, `currency` and `date` must be
right or nothing passes. `merchant`, `brand`, `card_last4` and
`payment_method` settle the rest. These are the fields to check first when a
receipt does not match.

See also: [matching.md](matching.md),
[entry-lifecycle.md](../statements/entry-lifecycle.md),
[context-map.md](../context-map.md)
