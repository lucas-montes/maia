# Receipt issues and read failures

**Status:** built and tested (2026-12-21); left: deploy the server and the desktop
together (the `/progress` and `/matching` answers changed), then delete this plan.

The receipts list and page each worked out what is wrong with a receipt, and
neither said why the last read failed. One answer each, from the server:

| Question | Answer | Kept |
|---|---|---|
| Where is it? | `document_reads.state` | stored |
| How did the last read go? | `document_reads.last_failure`: a reason and each model's failure | stored, structured |
| What is wrong with the receipt? | `receipt_issues`: code, severity, detail | computed; only `receipts.match_error` is stored |

## Decisions (2026-12-21)
1. Missing optional fields are `info`: never "needs you". They still make a
   strategy go on and a scheduled reading pick the receipt up (`needs_review`).
2. Statements share the failure format; their own issues are left for later.
3. Age alone is no fault: the page's "over 400 days before it was sent" rule
   goes (it would flag 92 of 232 open receipts, imported from old backups). A
   date after the day it was sent is wrong.
4. While matching failed, the shop, payment and lines are not called unknown:
   nobody looked. The fault is said instead, with Match again.
5. The desktop reuses its parts (`notice`, blocks, the Issue filter); no new
   design.

## Tasks
- [x] **T01 Matching inside the parse transaction.** Savepoint in
  `matching::after_parse`; a failure is kept in `match_error`. Done when a
  read receipt is matched, and the existing ones are matched again.
  Check: `matching::tests`. On a copy of the live database
  matching everything again changed nothing: scheduled runs and imports had
  already done it. The 172 receipts without a shop are from shops that do not
  exist yet (146 Intermarché).
- [x] **T02 Issues.** `receipt_issues.rs`: codes, severities, order.
  Check: `receipt_issues::tests`.
- [x] **T03 Structured read failures.** `reads::failure`, migration v39
  (old strings converted, `last_error` dropped), both drivers, the scheduler
  (a failed read is tried again up to N tries whatever reading there is; one
  lost to the budget is not counted). Check: `reads`, `db`,
  `scheduled_reading` tests.
- [x] **T04 API.** `issues` in `/receipt-pictures/progress` and `/matching`,
  from the same function; `lastFailure` in `readState` and the statement
  readings. Check: `reading_attempts_are_recorded`.
- [x] **T05 Desktop.** List, page, filter, confirm dialog and import summary
  read them; the duplicated rules and words go. Check: `pnpm test`, build.
- [x] **T06 Validation and cleanup** (all but the deploy)**.** On a copy of the live database both
  endpoints agree for every receipt; all tests; context updated; this plan
  deleted once deployed.

## Evidence (2026-12-21)
- Server 479, `ai`, `maia-read` and desktop 402 tests pass.
- Copy of the live database: v39 turned all 157 old errors into `models`
  failures; on 249 receipts the list and the page never differ, and the count
  of lines without a product is the page's own.

## Found, not changed
- `lines_total` takes a receipt-wide discount off lines that already have it:
  7 of the 18 receipts whose total is "off" add up without it.
