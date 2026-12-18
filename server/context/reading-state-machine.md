# Reading a document: the state machine

Receipts (a picture) and Firstrade statement PDFs are read by models through
one state machine. It decides every move; nothing else changes where a
document stands. A read always runs a **strategy** (named steps and a logic,
[receipts/reading.md](receipts/reading.md#strategies)); the machine knows
only that a read is under way, not how many steps it has.

| Part | Code |
|---|---|
| states, events, effects, `transition`, `keeps` (pure, no I/O) | `src/reads/machine.rs` |
| the stored row and `apply` (move + store in one call), `step_done` | `src/reads/mod.rs`, table `document_reads` (v28; `strategy_id`, `steps_done` since v35) |
| which steps run, in what order, and when a read stops | `src/ai_setup.rs` `Ai::steps`, `stops` |
| receipt driver | `handlers/receipt_ocr.rs` (`run_strategy`, `read_route`, `answered`, `finish`, `move_receipt`, `resume_unfinished`), `handlers/receipt_confirm.rs` (lock, unlock), `handlers/matching.rs` `put_reading` (a correction is `Choose`) |
| statement driver | `statements/firstrade_pdf.rs` (`extract`, `run`, `answer`, `finish`, `move_statement`), `handlers/statement_readings.rs` (`read_again`, `resume_unfinished`) |

```mermaid
stateDiagram-v2
  [*] --> Queued: Read
  Settled --> Queued: Read
  NeedsReview --> Queued: Read
  Failed --> Queued: Read
  Queued --> Reading: Start
  Reading --> Settled: Finished, current passes
  Reading --> NeedsReview: Finished, current fails
  Reading --> Failed: Finished, no reading
  Queued --> Queued: Restart
  Reading --> Queued: Restart
  Settled --> Settled: Choose, passes
  NeedsReview --> Settled: Choose, passes
  Settled --> Locked: Lock
  NeedsReview --> Locked: Lock
  Locked --> Settled: Unlock
```

- `Read { strategy }` stores the strategy on the row and clears `steps_done`
  and `last_error`; its effect `Read` starts the driver.
- The driver sends `Start`, runs the steps, and records each one done
  (`reads::step_done`). After each answer it decides whether the answer
  becomes current (`machine::keeps`: always when there is none, otherwise only
  when it is better) and whether the strategy stops (`stops`: `first` once a
  step answered, `untilComplete` once the current reading passes, `every`
  never). It ends with `Finished { current }`, whose argument is whether the
  current reading passes (`None`: there is none).
- `Choose` and `Unlock` go to NeedsReview when the reading does not pass;
  `Choose` applies it (effect `Apply`).
- `Restart` (busy → Queued, effect `Read`) carries on with the stored
  strategy from the steps not in `steps_done`. `Abandon` (busy → resting by
  the current reading) gives the read up.
- Every other pair is refused, and the refusal is the API's `409` message
  ("it is being read; read it again once that is done", "it is confirmed;
  reopen it to read it again").

**Busy** states are Queued and Reading. **Resting** are Settled, NeedsReview,
Failed (and Locked, which only Unlock leaves).

## What differs per kind

| | Receipt | Statement PDF |
|---|---|---|
| key | receipt id | the file's `source_hash` |
| passes | the reading does not miss too much (`receipt_completeness`, `minMissing` from Settings) | it adds up: start cash + rows = end cash, rows inside the period (`firstrade_pdf::reconcile`) |
| "better" answer | misses less (`Completeness::better_than`), never over a correction; with field trust set, the answer merged with the other models' readings (`receipt_merge`, a `merged` row) is what competes, and wins unless the current one misses less | adds up better (`adds_up_better`: cash, then count) |
| current reading | `receipts.parsed_json`; `current_reading_id` names its `receipt_readings` row (a model's, or `merged`), or `corrected` | `document_reads.current_json`; id of its `statement_readings` row, or `merged` |
| applying it | matching again (`matching::after_parse`), or the correction's effects | staging again (`statements::restage_firstrade_pdf`, `store::Staging::ReadAgain`) |
| Lock | confirming (`confirmed_at`) | not used |
| scheduled reading | `Read` with the scheduled strategy for `Failed`, `NeedsReview` and never read (`scheduled_reading`, cause `scheduled`; [receipts/reading.md#scheduled-reading](receipts/reading.md#scheduled-reading)) | the same, for a file whose final the user did not fix |
| after a restart | `Restart`, then the steps left (`receipt_ocr::resume_unfinished`, cause `resume`) | with a current reading and its statement found by `source_hash`: `Restart`, then the steps left; otherwise `Abandon`. A file with no reading waits for the next dump scan, which imports it again (`statement_readings::resume_unfinished`) |

Steps run batch-wide for receipts: `run_strategy` asks one step's model for
every receipt of the batch before the next step, so a local model loads once;
a receipt whose strategy stopped leaves the batch.

## Projections

- `receipts.upload_status` follows the state (`machine::upload_status`): `4`
  while busy, `3` failed, `2` otherwise. The phone and the desktop list read
  it; the phone's pushes may overwrite it, which is why it is not the truth.
- `receipts.parse_error` is the row's `last_error`.
- `GET /receipt-pictures/:id/matching` returns `readState` (`state`,
  `currentReadingId`, `strategyId`, `stepsDone`, `lastError`);
  `GET /statements/:id/readings` returns `state`, `lastError`, and `reading`
  (busy).

## Documents from before the machine

They have no row until their first move. `reads::load_receipt` infers one
from the receipt's columns (confirmed → Locked, `upload_status = 4` →
Queued, an error without a reading → Failed, a reading → Settled or
NeedsReview); `firstrade_pdf::record` from the newest saved
`<hash>[.<reader>].extract.json` (which is no longer written). v35 turned the
old `escalating` and `rereading` rows into `queued`, so they are read again
with the automatic strategy at the next start.

See also: [receipts/reading.md](receipts/reading.md),
[statements/pdf-readings.md](statements/pdf-readings.md)
