# Receipts: from picture to linked transaction

How a receipt picture becomes a reading, which model reads it, what is saved
about that, how a better model reads it again and how readings are compared,
and how the result reaches a statement transaction. The matching rules in
full, with stores, lines and endpoints, are in [matching.md](matching.md).

## The steps

| # | Step | Uses a model? | Code |
|---|---|---|---|
| 1 | The picture is uploaded and stored, and the receipt is queued (`Enqueue`; `202`) | no | `handlers/receipt_ocr.rs` `upload_receipt_picture` |
| 2 | A background job reads the picture into a `ParsedReceipt` | **yes**, task `receipt_ocr` | `run_job`, `ai/src/model.rs` `ModelChain` |
| 3 | If that reading misses too much, the same job reads it again with the better models and keeps the more complete reading | **yes**, task `receipt_ocr_better` | `run_job` → `answered`, `src/receipt_completeness.rs` |
| 4 | Rules find the store, then the transaction, then price the lines | no | `matching/mod.rs` `run` |
| 5 | Step 4 runs again for every read receipt after each statement import | no | `handlers/statements.rs` → `matching::run_all` |
| 6 | "Improve with AI", on demand: proposals for what is still open | **yes**, task `receipt_matching` | `matching/assist.rs` |
| 7 | Compare, on demand: the user fixes the final beside one model reading, field by field, line by line, or as JSON | no | desktop `lib/receiptCompare.ts`, saved through `PUT /reading` |

Automatic matching never calls a model. A model only reads the picture, or
makes proposals the user has to accept.

**The queue.** Uploads are accepted at once. Up to 16 receipts are worked on at
a time (`AppState::ocr_slots`), which only bounds the pictures held in memory;
how many calls go to each model is that model's own limit (below). The picture
is read from disk when its turn comes. Every step is a move of the reading state
machine ([../reading-state-machine.md](../reading-state-machine.md)). At startup,
receipts in a busy state are read again from the start (`resume_unfinished`,
`Restart`), because their jobs died with the last
process. `reading_queue.rs` keeps the order in memory, with the model each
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

**Configuration** (migration v30, `maia_read::ai_setup`, `src/ai_setup.rs`). The
database holds what runs: `ai_models` (id, `provider`: `gemini`, `openai` for any
compatible server such as Ollama, `openrouter`; `model`, `base_url`, `vision`,
`max_concurrent`, `requests_per_minute`, `enabled`, `origin` `nix` or `user`) and
`ai_routes` (each task's routes in order: one `model_id`, or an `ocr_model_id`
that transcribes first and a `model_id` that fills the schema, with or without
the picture). `ai_field_trust` holds each task's trust per field group (see Merging by
field trust) and `ai_settings` small values (`pipelines_seeded`,
`error_retention_days`).

- **Seeding.** At start (`AppState::new` → `ai_setup::seed`) every model in
  `services.maia.models` that the database lacks is added (`origin = nix`); a
  model already there is never overwritten. Nothing else comes from Nix:
  pipelines, field trust, reading again and the error retention are set only
  in Settings › Models & pipelines. (Pipelines a database got from the old
  `services.maia.tasks` seed are kept as they are.)
- **Keys** stay in the secrets file under `models.<id>`, for any model id.
- **What runs** is one `ai_setup::Ai`: the enabled models built once as an
  `ai::ModelSet` (`model_health::model_set`) and each task's chain cut from it,
  so a model's health and call slots are shared by all tasks. Handlers take it
  with `state.ai()` or `state.chain(task)`. `AppState::reload_ai` builds it again
  from the database without a restart; models whose specs did not change are
  kept with their slots and health, and work under way keeps the chain it took.
  A pipeline of one-model routes is one chain (cool-downs order it). With a
  two-step route (`ocr_model_id`) the routes run one by one
  (`receipt_ocr::read_pipeline`), those whose models are ready first, and the
  first that answers wins: the OCR model gets the picture and
  `TRANSCRIBE_INSTRUCTION` with no schema and answers plain text; the second
  model gets that text after the receipt instruction (and the picture, when
  `with_picture`), and fills the schema. Its answer is cleaned like any
  reading. A failed transcript ends the route. `Ai::can_run(task)` counts a
  route whose models are both running, so a pipeline of only two-step routes
  can still read.
- **Changing them** (`handlers/ai_setup.rs`, from this computer only: a
  model's address decides where its key is sent). Each change is applied at
  once (`reload_ai`).
  - `GET /ai/models`: each model, `keySet` (never the key), the pipelines it
    is in, its `figures` over the error retention window (calls, usable,
    usable with a failed check, cleaned, average time; `model_errors::figures`,
    merges left out), `secretsFile` and `retentionDays`. `POST` adds one
    (`origin = user`; `409` when the
    id exists); `PATCH /ai/models/:id` changes the fields sent (`null` clears
    one; taking vision from a model a pipeline reads pictures with is `409`);
    `DELETE` is `409` while a pipeline uses it and takes its field trust with
    it. `POST /ai/models/:id/test` sends one tiny structured request.
  - `GET /ai/pipelines`, `GET/PUT /ai/pipelines/:task {routes: [{modelId,
    ocrModelId?, withPicture?}]}` (task as `receiptOcr` or `receipt_ocr`). A
    reading task needs vision models, and so do a two-step route's first step
    and a second step sent the picture; text tasks have no two-step routes.
  - `GET/PUT /ai/trust/:task {groups: {shop|date|totals|vat|lines: [ids]}}`.
  - `GET/PUT /ai/reading {escalate, minMissing}`: reading again (below).
  - `GET /ai/errors?model&task&kind&field&page&perPage`: the error log
    (below); `GET/PUT /ai/errors/retention {days}` (1–365; a change prunes at
    once and returns what it deleted).
- The desktop edits all of it in Settings › Models & pipelines
  (`desktop/src/views/settings/models.ts`, `lib/aiSetup.ts`; through the
  `matching_request` proxy, which allows `/ai/` and `PATCH`): Pipelines (each
  task's routes in order, moved up and down, edited in place, two-step routes
  for reading tasks; whether and when a reading is read again, saved at
  once), Field trust (`receipt_ocr`'s groups, saved together), Models
  (each model's service, key, health and figures; add, change, turn off,
  test, delete in a form) and Errors (filters, paged log, retention).

| Pipeline (`ai_routes.task`) | Used for | When it has no usable model |
|---|---|---|
| `receipt_ocr` | reading pictures; only `vision = true` models | upload and "Read again" answer `503` |
| `receipt_ocr_better` | reading again when the first reading misses too much; vision only | no escalation; `POST /read` without a model answers `503` |
| `receipt_matching` | "Improve with AI" | that button answers `503`; the rules still run |
| `statement_extraction` (and `statement_extraction_better`) | Firstrade PDFs, unrelated to receipts | |

**Selection is list order.** `ModelChain::run` asks the models that are
available in list order and stops at the first usable answer. A model that is
cooling down is skipped and asked only after every other model in the run
failed (the one back soonest first, a refused key last). It moves on to the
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
shows both under Settings › Models & pipelines.

## Reading again with a better model

**Completeness** (`src/receipt_completeness.rs`). A reading misses a *key
field* when `merchant` is empty, `date` cannot be read or is before 2000, `total` is 0, or
`currency` is not three letters. Otherwise it counts empty `tax_id`,
`payment_method`, `address`, `receipt_number`, `vat`, no lines, `card_last4` on
a card payment, and every failed check. It is *incomplete* when a key field is
missing or the count reaches `minMissing` (default 3, 1–50).

**When** (`escalate`). Both are `ai_settings` (`receipt_escalate`,
`receipt_min_missing`), set from Settings with `GET/PUT /ai/reading
{escalate, minMissing}` and applied at once (they live in `Setup.reading`,
reloaded with the rest):

| Mode | Behaviour |
|---|---|
| `auto` (default) | the reading job saves the first reading, runs matching, and the machine escalates: the same job reads it with the `receipt_ocr_better` pipeline |
| `button` | only from the receipt page, "Read with …" |
| `off` | never; the button is hidden |

`POST /receipt-pictures/:id/read {model?}` reads with the named vision model,
else the `receipt_ocr_better` pipeline (`202`; `409` while it is being read or once it
is confirmed). Its rows have `cause = 'escalate'`.

**Which reading is current** (`answered`, `machine::keeps`): a first reading
always; a later one (escalating, or read with a chosen model) only when it misses
fewer key fields, or as many and fewer things in all, and never over a
correction. A confirmed receipt is Locked and is not read at all. Both stay in
`receipt_readings` either way; `document_reads.current_reading_id` names the
current one (`corrected` after a correction). If every better model fails, the
reading the receipt had stays and the machine rests on it (Settled or
NeedsReview), not Failed.

## Reading with every local model

`POST /receipt-pictures/:id/read-each {models?}` (`read_with_each_model`) asks
**each** vision model of the `receipt_ocr` pipeline (or each one named) in turn, not
the first that answers, so the cheap models can be compared with each other and
with the better ones before paying for those. Every attempt is a
`receipt_readings` row with `cause = 'each'`, failures too. The most complete
answer (`Completeness::better_than`; the first of equals) is the job's answer
and becomes current under the same rule as a better model's (above): always on
a first reading, otherwise only when it misses less, never over a correction.
`202`; `409` while it is being read or once it is confirmed; `503` with no
model to ask. It also works on a receipt never read.

`POST /receipt-pictures/read-each {ids, models?}` (`read_many_with_each_model`,
`run_batch`) does the same for many receipts **model by model**: the first
model reads every one, then the next, so a local server loads each model once
instead of swapping for every receipt. Receipts that can be read move to
Rereading at once; the rest come back in `refused` with why. Each receipt moves
on once every model has read it. The desktop's "Read with local models" sends
this, one receipt or many, and "Read with…" sends it with the one model chosen. In the machine it is
`ReadEach` → Rereading (`Effect::ReadEach`); it never escalates by itself. A server restart in the middle reads it again from the start with the
first models (`Restart`), not with each one: send it again to compare them.

## Merging by field trust

With field trust set (Settings › Models & pipelines › Field trust;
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

Trust is `receipt_ocr`'s lists, then `receipt_ocr_better`'s appended. When a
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
| the last failure, naming every model tried | `receipts.parse_error` |
| every attempt, with the raw answer, timing, tokens and what it missed | `receipt_readings`, since migration v21 (`missing_json` since v27) |
| each model's cool-down | `model_health`, since migration v27 |
| where reading it stands, and which reading is current | `document_reads` (kind `receipt`), since migration v28; `upload_status` and `parse_error` follow it |
| who decided the store and the link | `receipts.store_source`, `receipts.link_source`: `auto`, `ai` or `manual` |
| each change the receipt made | `receipt_effects`, with `before`/`after`, `source`, and `model` for an accepted AI proposal |
| pairs the user undid | `receipt_rejections` |

The model is shown as "Read by" on the desktop's receipt page. The API returns
it as `readBy` in `GET /receipt-pictures/:id/matching` and as `model` in
`GET /receipt-pictures/:id/parse`. The matching page also returns
`completeness` (`report`, `incomplete`) and `escalation` (`mode`, `minMissing`,
the better models and whether each is available).

`parsed_json` is the `ParsedReceipt` struct written back out, not the model's
own text: a key the struct does not know is dropped.

## Every attempt: `receipt_readings`

Server-only, migration v21, written by `src/receipt_readings.rs`. One row per
call, whether its answer was used or not; a model asked again after a rate
limit has two. "Read again" and reading with a better model add rows and never
replace any. `receipts.parsed_json` stays the current reading and the only one
matching uses. Receipts read before v21 have no rows.

| Column | Meaning |
|---|---|
| `run_id`, `position`, `cause` | the read it belongs to, its place in the order tried, and `upload`, `reread`, `resume` or `escalate` |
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
| `lines_total` | the lines less the receipt-wide discounts make `total`, to the cent (5 cents for cash) |
| `line_prices` | `quantity × unit_price − discount` is each line's `price`; a `g` or `ml` line may be priced per kg or l |
| `vat` | each `base × rate` is its `amount`, within 3 cents |
| `date` | it can be read, is at most a day ahead and is not before 2000 (old receipts are imported, so age alone is no fault) |
| `tax_id` | an OIB, SIRET or SIREN has a valid check digit |
| `website` | it is one web address (`receipt_normalize::website`), not the street |
| `vat_number` | it is a country prefix and digits, not a VAT rate line |

A failed check counts toward completeness (step 3) and nothing else: it changes
neither the reading nor the matching. The receipt page runs them on the current
reading, so receipts read before v21 have them too, and lists the failed ones
under "Check this reading".

## What the model is asked, and the cleaning

The model gets `receipt_ocr::RECEIPT_INSTRUCTION` beside the picture (each
`ai::StructuredOutput` type gives its own instruction) and the `ParsedReceipt`
schema, whose descriptions say what each field is and is not. The rules: copy
as printed; a field not printed is null; never put one field's text in another
(the street is not a website, `A 5,50%` is not a VAT number); the **date as
printed**, not converted; the VAT letter of each rate in `vat[].code` and
`items[].vat_code`. Asking for ISO made small models copy the printed digits
into the ISO slots (18.09.2026 became `1809-09-20`).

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

The cleaning never invents a value. What it dropped or moved is the attempt's
`cleaned` check in `receipt_readings.checks_json` (failed, naming each value);
it does not count toward completeness. The model's own text stays in
`raw_text`. Readings saved before this (2026-12-11) are not cleaned: read them
again.

## The error log: `model_errors`

What went wrong with the models, for receipts, statements and matching
(`model_errors.rs`, v33), one row each, with its pipeline (`task`), model,
`source` (`receipt:<id>`, `statement:<source>`) and reading:
- `kind` an `ai::Failure` (`quota`, `timeout`, `bad_json`…): a call that
  failed (`record_parts`, `statement_readings::record`, matching's assist);
- `kind` `cleaned`: a value the cleaning dropped or moved, `field`, `seen`
  (what the model wrote) and `detail` (what was done);
- `kind` `check`: a failed check of a reading, `field` its name (a
  statement's are text, no field).
A receipt run on escalation is logged under `receipt_ocr_better`, any other
under `receipt_ocr`. Kept `ai_settings.error_retention_days` (default 30),
then deleted, once at start and daily (`model_errors::spawn`), with the
failed attempts (`outcome != 'ok'`) of `receipt_readings` and
`statement_readings`; readings that answered are kept.

## Known gaps

- **Automatic escalation does not compare beyond completeness.** Two readings
  that miss as much keep the first; the user compares them.
- **A cool-down is per model, not per task.** A model refused for being too
  slow on images also rests for text tasks.
- **"Improve with AI" and statement PDFs** get the shared limits and
  cool-downs, but no escalation or compare.
- **AI proposals that were not accepted** are not kept.
- **Two-step routes are untested on real models**: no comparison yet of
  glm-ocr → gemma4 against gemma4 alone (Ollama was down when they shipped).
- **A merge uses each model's latest reading, however old**, read with
  whatever prompt it had then; a deleted model's reading can still be the
  base (its trust is gone with it).
- **Built on assumptions to confirm**: a two-step route sends the picture to
  its second step by default; field trust offers every vision model; a model
  that needs a key and has none is marked, not kept out of pipelines.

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
