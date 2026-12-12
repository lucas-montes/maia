# Reading a document: the state machine

Receipts (a picture) and Firstrade statement PDFs are read by models through
one state machine. It decides every move; nothing else changes where a
document stands.

| Part | Code |
|---|---|
| states, events, effects, `transition` (pure, no I/O) | `src/reads/machine.rs` |
| the stored row and `apply` (move + store in one call) | `src/reads/mod.rs`, table `document_reads` (v28) |
| receipt driver | `handlers/receipt_ocr.rs` (`run_job`, `answered`, `move_receipt`), `handlers/receipt_confirm.rs` (lock, unlock), `handlers/matching.rs` `put_reading` (a correction is `Choose`) |
| statement driver | `statements/firstrade_pdf.rs` (`extract`, `answer`, `move_statement`, `abandon_unfinished`), `handlers/statement_readings.rs` |

```mermaid
stateDiagram-v2
  [*] --> Queued: Enqueue
  Queued --> Reading: Start
  Reading --> Settled: Answered, passes
  Reading --> Escalating: Answered, fails, better models
  Reading --> NeedsReview: Answered, fails, none
  Escalating --> Settled: Answered, passes
  Escalating --> NeedsReview: Answered, fails
  Rereading --> Settled: Answered, passes
  Rereading --> NeedsReview: Answered, fails
  Reading --> Failed: AllFailed, no reading
  Escalating --> NeedsReview: AllFailed
  Settled --> Queued: Enqueue
  NeedsReview --> Queued: Enqueue
  Failed --> Queued: Enqueue
  Settled --> Rereading: Reread
  NeedsReview --> Rereading: Reread
  Failed --> Rereading: Reread
  Settled --> Rereading: ReadEach
  NeedsReview --> Rereading: ReadEach
  Failed --> Rereading: ReadEach
  [*] --> Rereading: ReadEach
  Settled --> Settled: Choose, passes
  NeedsReview --> Settled: Choose, passes
  Settled --> Locked: Lock
  NeedsReview --> Locked: Lock
  Locked --> Settled: Unlock
```

`ReadEach { models }` (receipts' "Read with local models") asks each model in
turn and answers with the most complete reading. Also: `AllFailed` from any reading state goes to Settled, NeedsReview or
Failed by the reading the document still has; `Choose` and `Unlock` go to
NeedsReview when the reading does not pass; `Restart` (any busy state →
Queued, read from the start) and `Abandon` (any busy state → resting, the
read given up). Every other pair is refused, and the refusal is the API's
`409` message ("it is being read; … once that is done", "it is confirmed;
reopen it to …").

**Busy** states are Queued, Reading, Escalating, Rereading. **Resting** are
Settled, NeedsReview, Failed (and Locked, which only Unlock leaves).

## What differs per kind

| | Receipt | Statement PDF |
|---|---|---|
| key | receipt id | the file's `source_hash` |
| passes | the reading does not miss too much (`receipt_completeness`, `minMissing` from Settings) | it adds up: start cash + rows = end cash, rows inside the period (`firstrade_pdf::reconcile`) |
| better models | the `receipt_ocr_better` pipeline, only when `escalate` is `auto` (Settings) | the `statement_extraction_better` pipeline |
| "better" answer | misses less (`Completeness::better_than`), never over a correction; with field trust set, the answer merged with the other models' readings (`receipt_merge`, a `merged` row) is what competes, and wins unless the current one misses less | adds up better (`adds_up_better`: cash, then count) |
| current reading | `receipts.parsed_json`; `current_reading_id` names its `receipt_readings` row (a model's, or `merged`), or `corrected` | `document_reads.current_json`; id of its `statement_readings` row, or `merged` |
| applying it | matching again (`matching::after_parse`), or the correction's effects | staging again (`statements::restage_firstrade_pdf`, `store::Staging::ReadAgain`) |
| Lock | confirming (`confirmed_at`) | not used |
| after a restart | `Restart`: read again from the start (`resume_unfinished`) | `Abandon`: keep the reading it had; a file with none is forgotten and the next dump scan imports it again (`abandon_unfinished`) |

A first reading always becomes current (`machine::keeps`); one from
escalating or re-reading only when it is better.

## Projections

- `receipts.upload_status` follows the state (`machine::upload_status`): `4`
  while busy, `3` failed, `2` otherwise. The phone and the desktop list read
  it; the phone's pushes may overwrite it, which is why it is not the truth.
- `receipts.parse_error` is the row's `last_error`.
- `GET /receipt-pictures/:id/matching` returns `readState`;
  `GET /statements/:id/readings` returns `state`, `lastError`, and `reading`
  (busy).

## Documents from before the machine

They have no row until their first move. `reads::load_receipt` infers one
from the receipt's columns (confirmed → Locked, `upload_status = 4` →
Queued, an error without a reading → Failed, a reading → Settled or
NeedsReview); `firstrade_pdf::record` from the newest saved
`<hash>[.<reader>].extract.json` (which is no longer written).

See also: [receipts/reading.md](receipts/reading.md),
[statements/pdf-readings.md](statements/pdf-readings.md)
