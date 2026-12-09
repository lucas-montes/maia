# Receipts: from picture to linked transaction

How a receipt picture becomes a reading, which model reads it, what is saved
about that, and how the result reaches a statement transaction. The matching
rules in full, with stores, lines and endpoints, are in
[matching.md](matching.md).

## The steps

| # | Step | Uses a model? | Code |
|---|---|---|---|
| 1 | The picture is uploaded and stored, and the row is set to `parsing` (`202`) | no | `handlers/receipt_ocr.rs` `upload_receipt_picture` |
| 2 | A background job reads the picture into a `ParsedReceipt` | **yes**, task `receipt_ocr` | `run_ocr`, `ai/src/model.rs` `ModelChain` |
| 3 | Rules find the store, then the transaction, then price the lines | no | `matching/mod.rs` `run` |
| 4 | Step 3 runs again for every read receipt after each statement import | no | `handlers/statements.rs` → `matching::run_all` |
| 5 | "Improve with AI", on demand: proposals for what is still open | **yes**, task `receipt_matching` | `matching/assist.rs` |

Automatic matching never calls a model. A model only reads the picture, or
makes proposals the user has to accept.

**The queue.** Uploads are accepted at once, but only two receipts are read at
a time (`AppState::ocr_slots`); the others wait on `parsing`. A folder sent in
one go would otherwise hit the first model's rate limit and fall through to
the weaker ones. The picture is read from disk when its turn comes. At startup,
receipts still on `parsing` are queued again (`resume_unfinished`), because
their jobs died with the last process. `reading_queue.rs` keeps the order in
memory, so the desktop can show who is being read and who is next.

**Sending a folder.** The desktop's "Import folder"
(`desktop/src-tauri/src/receipt_folder.rs`) takes every picture in a folder
and its subfolders, without hidden files and links. It leaves out empty files,
files over the server's 20 MB limit, and pictures byte-identical to a live
receipt's or to another in the folder: a second copy of a receipt would stop
both from being linked automatically. It asks before sending, then sends one
picture per request. "Import receipts" and the phone do not check for
duplicates.

## Which model reads it

**Configuration.** `services.maia.models` (`nix/module.nix`) declares the
models by id: `provider` (`gemini`, `openai` for any compatible server such as
Ollama, `openrouter`), `model`, `baseUrl` and `vision`. `services.maia.tasks`
gives each task an ordered list of those ids. API keys are set in the desktop
Settings and live in the per-user overlay. The chains are built once, in
`AppState::new`, so a change needs a server restart.

| Task | Used for | When the list is empty |
|---|---|---|
| `receiptOcr` | reading pictures; only `vision = true` models | upload and "Read again" answer `503` |
| `receiptMatching` | "Improve with AI" | that button answers `503`; the rules still run |
| `statementExtraction` | Firstrade PDFs, unrelated to receipts | |

**Selection is list order, nothing else.** `ModelChain::run` tries the first
model and stops at the first usable answer. There is no scoring, no comparison
between models and no choice by receipt type or cost. It moves on to the next
model after:
- an API or network error (key, quota, 5xx), or a timeout (90 s for Gemini,
  120 s for OpenAI-compatible servers);
- an answer that is empty, not JSON, or does not fit `ParsedReceipt`.

An OpenAI-compatible server that answers `400` to `json_schema` is retried
once with `json_object` and the schema in the prompt, as part of the same
attempt.

**Limits.** `ai/src/http.rs` tells two kinds apart from the provider's answer:

| Limit | Reading a picture | "Improve with AI", statement PDFs |
|---|---|---|
| **Busy**: too many requests for now | waits as long as the provider asks (15 s if it does not say) and asks the same model once more, then moves on | moves on at once |
| **Busy for over a minute** | moves on; the model is left for last for that time, at most an hour | the same |
| **Used up**: the day's quota or the credit | moves on; the model is left for last for an hour | the same |

"Left for last" means it goes to the end of the list, so it is still tried if
every other model fails. Each task remembers this separately, and a restart
forgets it. While a model is left for last it has no row in
`receipt_readings`, unless it was reached.

If every model fails, the receipt ends as an error naming each failure.
Nothing retries it later; "Read again" does.

"Usable" means it fits the schema, not that it is right. A wrong total from
the first model is accepted and the second model is never asked. "Read again"
starts from the top of the same list; a model cannot be picked for one
receipt.

## What is saved

| What | Where |
|---|---|
| the picture | `receipt_pictures/<id>.<ext>` beside the database, or the archive |
| the extracted JSON | `receipts.parsed_json` |
| what the model read, when the user corrected it | `receipts.model_json`, since migration v23 |
| the model that read it | `receipts.parsed_model`, as `<config id> (<provider model>)`, since migration v18 |
| the last failure, naming every model tried | `receipts.parse_error` |
| every attempt, with the raw answer, timing and tokens | `receipt_readings`, since migration v21 |
| who decided the store and the link | `receipts.store_source`, `receipts.link_source`: `auto`, `ai` or `manual` |
| each change the receipt made | `receipt_effects`, with `before`/`after`, `source`, and `model` for an accepted AI proposal |
| pairs the user undid | `receipt_rejections` |

The model is shown as "Read by" on the desktop's receipt page. The API returns
it as `readBy` in `GET /receipt-pictures/:id/matching` and as `model` in
`GET /receipt-pictures/:id/parse`.

`parsed_json` is the `ParsedReceipt` struct written back out, not the model's
own text: a key the struct does not know is dropped.

## Every attempt: `receipt_readings`

Server-only, migration v21, written by `src/receipt_readings.rs`. One row per
call, whether its answer was used or not; a model asked again after a rate
limit has two. "Read again" adds rows and
never replaces any. `receipts.parsed_json` stays the current reading and the
only one matching uses. Receipts read before v21 have no rows.

| Column | Meaning |
|---|---|
| `run_id`, `position`, `cause` | the read it belongs to, its place in the order tried, and `upload`, `reread` or `resume` |
| `model_id`, `provider`, `model` | the config id, the provider, the provider's model name |
| `outcome`, `error` | `ok`, or why the answer was not used: `rate_limited`, `quota_exhausted`, `api_error`, `timeout`, `network_error`, `empty`, `incomplete`, `bad_json`, `schema_mismatch` (the error names the field) |
| `raw_text` | the model's own text, untouched |
| `parsed_json`, `checks_json` | the reading and its checks at that moment; `ok` rows only |
| `duration_ms` | the whole call, including a `json_object` retry but not the wait for a rate limit |
| `input_tokens`, `output_tokens`, `thought_tokens` | as reported by the provider; output includes thinking |
| `prompt_hash`, `schema_hash` | fingerprints of `RECEIPT_INSTRUCTION` and the `ParsedReceipt` schema; a new value means the prompt or schema changed |
| `image_bytes`, `image_mime` | the picture that was sent |

The receipt page lists the attempts without their texts.
`GET /receipt-pictures/:id/readings` returns everything. To compare models:

```sql
SELECT model_id, outcome, count(*), avg(duration_ms), avg(output_tokens),
       sum(checks_json LIKE '%"failed"%') AS with_failed_checks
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
| `date` | it can be read and is at most a day ahead |
| `tax_id` | an OIB, SIRET or SIREN has a valid check digit |

The checks only report: a failed one changes neither the reading, the model
used nor the matching. The receipt page runs them on the current reading, so
receipts read before v21 have them too, and lists the failed ones under "Check
this reading".

## Known gaps

- **A failed check does not try the next model.** That would change which
  model wins, so it should wait until the checks have proved reliable on real
  receipts.
- **AI proposals that were not accepted** are not kept.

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
