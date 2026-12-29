# The document pipeline: stages, events, monitoring

**Status:** phase 1 built and tested (2026-12-21), not deployed; phases 2 and 3
not started. Builds on `receipt-issues.md`
(built, not deployed): issues and structured read failures.

Receipts first, then statement PDFs, then CSV statements. The machine that
reads documents (`reads::machine`) stays; what is missing is around it.

## The stages

One order, one name for each, used by the code, the events and the screens:

| Stage | Does | Validates | Fails as |
|---|---|---|---|
| `receive` | stores the picture and the row, queues it | type, size, id | the upload is refused; nothing is left behind |
| `read` | asks the strategy's models | the answer is JSON of the right shape | `last_failure` |
| `clean` | normalises values (`receipt_normalize`) | each field's form | a `Fix` per value |
| `check` | sums, dates, tax numbers, completeness | the reading adds up | issues |
| `choose` | keeps the better reading, or a merge | against the current one | an error, today only logged |
| `match` | shop, payment, products | one candidate only | `match_error` |
| `confirm` | the user locks it; the picture is filed | issues are shown first | the request is refused |

## What the audit found (live data to 2026-12-21)

Sound: every state move goes through one function; no receipt lacks its state
row, disagrees with it, points to a missing shop, payment, reading or picture,
or shares a payment.

1. **Cool-downs do nothing for strategies.** `ModelChain::order` puts a cooling
   or disabled model last, but each step is a chain of one, so it is asked
   anyway. 5,741 of 7,563 calls went to a model that had failed its last 20;
   13 answered.
2. **A failed upload can lose a picture.** `upload_receipt_picture` queues the
   receipt before it stores the file. If storing fails, the retry is taken for
   "being read" and accepted, and the phone deletes its copy. Not seen to have
   happened.
3. **The scheduled run reports failures as "to review".** `tally` looks at the
   state only: the run of 2026-12-19 says 94 to review, 0 failed; for those 94
   every model failed.
4. **Errors that end in the log only:** an answer that could not be saved
   (`answered`), a read that could not finish (`finish`), a step not marked
   done, matching after an import (`run_all`).
5. **One receipt can stop all matching:** `run_all` is one transaction that
   ends at the first error.
6. **A read whose task dies stays `reading`** until the server restarts; nothing
   looks for it.
7. **No history.** `document_reads` keeps the latest state. When a stage ran,
   how long it took and why it moved cannot be answered.
8. **Transformations have no version.** 90 receipts still use a reading made
   before the cleaning existed (2026-12-11).
9. **`GET /health` always says ok.**
10. **`lines_total` takes off discounts already in the lines:** 7 of the 18
    receipts whose total is "off".
11. **A re-sent, unconfirmed receipt loses the user's corrections**
    (`model_json = NULL` on conflict).
12. **Bank CSVs are not checked against their balance.** Only PDFs are. Crédit
    Agricole's opening balance is worked out from the closing one and the
    lines, so a missing line cannot show; Trading 212's CSV has no balances.

## Design

- **`src/pipeline/`**: `Stage`, `Outcome` (`ok`, `failed`, `skipped`), and one
  `run_stage` that times a stage, records its event and returns its typed
  error. No stage is run around it.
- **Stage events go in the event log** (`events`, `src/events/`, built by
  `workflows-and-matching.md`), not a table of their own: class `signal`,
  kind `stage.<name>` (`stage.read`, `stage.check`, …), about the document
  as `receipt.read`/`statement.read` are (a receipt: `receipts`/its id; a
  statement: `document_reads`/its hash), `run_id` the workflow run when one
  is going, and `data: {outcome, code, detail, startedAt, durationMs,
  version, cause, readRun}` (`readRun` the reading's own run id). A state
  move writes its event in the same transaction (`reads::apply`). Signals
  are kept the signal retention (30 days unless set, once every workflow
  cursor has passed them); T04 extends `events::prune` to keep each
  document's latest `stage.*` event per kind. Workflows can react to them
  like any event, and a document's History shows them under What happened.
- **State stays in `document_reads`.** Events explain it, they never decide it:
  no event sourcing.
- **Transformations are pure and versioned:** `clean` and `check` carry a
  version. The models' text is kept (`receipt_readings.raw_text`), so an older
  reading is transformed again without asking a model; never over a correction
  or a confirmed receipt.
- **Invariants** (the queries of the audit) as one function, run at start and
  daily: state and columns agree, no dangling links, pictures exist, nothing
  busy for longer than an hour.

## Tasks

Phase 1, faults (each on its own, no new tables):
- [x] **T01 Cool-downs hold.** A step whose model is cooling or refused is
  skipped; the read says until when (`resting`). Rests of a minute or less are
  waited out. Reads by hand still ask, and so do PDF imports: nothing retries a
  file that failed to import. Test: `a_resting_model_is_only_asked_by_hand`.
- [x] **T02 Uploads are safe.** Store the file, then row and state in one
  transaction; a retry counts as received only when the picture is there; a
  re-sent receipt keeps its corrections. Test:
  `an_upload_is_accepted_only_with_its_picture_and_keeps_corrections`.
- [x] **T03 Nothing ends in the log only.** `run_all` matches each receipt
  under its own savepoint; an answer that cannot be saved or staged is a failure
  of the document; the scheduled run counts failed reads as failed; `lines_total`
  accepts lines with or without the discount. Left for T04 and T06: a
  read whose end cannot be stored stays `reading`, and a resumed read does not
  know that a step answered before the restart.

Phase 2, the pipeline:
- [ ] **T04 Stages and events.** `src/pipeline/`, `stage.<name>` signals in
  `events` with their prune exception, receipts moved onto `run_stage`.
  Check: one upload gives one event per stage, in order, also when a stage
  fails; pruning keeps each document's latest per stage.
- [ ] **T05 Versioned transformations.** Versions, transforming again, and the
  90 old readings brought up to date. Check: on a copy of the live database,
  list what changes before it is applied.
- [ ] **T06 Watchdog and invariants.** A dead or overdue read becomes a failure
  and can be tried again; invariants at start and daily.
- [ ] **T07 Statements on the same stages.** PDFs, then CSV and feeds. A
  Crédit Agricole opening balance is compared with the previous statement's
  closing one.

Phase 3, monitoring:
- [ ] **T08 `GET /pipeline/health`.** Per stage: waiting, running, failed,
  success and typical time over 24 hours and 7 days; models with success rate
  and rest; broken invariants; the last runs. `/health` reports degraded.
- [ ] **T09 Desktop.** A Pipeline page in the AI group from the existing parts;
  a timeline of stages in a document's History; one Overview line only when
  something is wrong.
- [ ] **T10 Notifications.** Once when a problem starts and once when it ends:
  a model that failed its last 20 calls, a stage failing repeatedly, a broken
  invariant.
- [ ] **T11 Validation and cleanup.** The audit's queries again on a copy of the
  live database; all tests; context updated; this plan deleted.
