# Plan: reading-state-machine

**Status:** completed 2026-12-10, not deployed (part of v28). Current state is in `context/reading-state-machine.md`; this plan is disposable.

## Change summary

Receipts and Firstrade statement PDFs are read through one explicit, stored state machine instead of state spread over `upload_status`, an in-memory set, the newest cache file and a `reread:` marker.

## Task stack

- [x] T01: Pure machine: states, events, effects, `transition`, `keeps` (status:done)
  - Evidence: 9 tests in `reads::machine` (every legal move, every refusal while busy or locked, restart and abandon, `upload_status`).
- [x] T02: `document_reads` (v28) and `reads::apply`, inference for documents from before it (status:done)
  - Evidence: 4 tests in `reads` (a refused move changes nothing, receipt projections, inference for receipts and statements).
- [x] T03: Receipts on the machine: upload, read again, better model, escalation, correction (`Choose`), confirm/reopen (`Lock`/`Unlock`), restart (status:done)
  - Evidence: all server tests; `a_reading_that_misses_too_much_is_read_again_by_a_better_model` checks the state, the current reading and a refused `Lock`. Standalone server: confirm refused while escalating; killed mid-escalation, the restart read it again and it settled.
- [x] T04: Statements on the machine: import, escalation, read again, choose/merge, abandon at startup; explicit `store::Staging::ReadAgain`; cache file and in-memory set removed (status:done)
  - Evidence: `a_statement_keeps_every_model_reading_and_stages_the_chosen_one` checks states, a `409` while re-reading and `abandon_unfinished`. Standalone server with the real June 2022 PDF: settled → needs_review (chose local) → `409` while re-reading → settled (better), restart while re-reading kept the reading.
- [x] T05: Desktop shows the state (status:done)
  - Evidence: `readingNote` tests; `tsc`; vitest 310; `cargo check -p maia-ui`.
- [x] T06: Validation and cleanup (status:done)
  - Evidence: `cargo test` maia 395 (ai 21, maia-read 70); context `reading-state-machine.md`, `receipts/reading.md`, `statements/pdf-readings.md`, overview, context map.
