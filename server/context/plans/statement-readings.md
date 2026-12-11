# Plan: statement-readings

**Status:** completed 2026-12-10, not deployed (database goes to v28). Current state is in `context/statements/pdf-readings.md`; this plan is disposable.

## Change summary

Firstrade PDF statements keep every model's reading (its JSON, text, checks and the page text it was sent), are read again by better models when a reading does not add up, and can be compared on the statement page, where the user stages one reading or a row-by-row merge. Trades pending settlement are cut before the model sees the text.

## Task stack

- [x] T01: Cut "Executed Trades Pending Settlement" (status:done)
  - Done when: no pending row reaches the model, every settled row does; old saved readings are not reused.
  - Evidence: `trades_pending_settlement_are_cut_out_across_pages`, `a_pending_section_without_its_total_ends_at_the_next_total`; the ignored `real_statements_keep_every_settled_row_and_no_pending_one` over the user's 21 PDFs (6 pending rows in 4 statements cut, every settled row kept). Saved readings keyed by `<hash>.<reader>`.
- [x] T02: `statement_readings` (v28) and recording every call (status:done)
  - Evidence: `a_statement_keeps_every_model_reading_and_stages_the_chosen_one`.
- [x] T03: `statementExtractionBetter` and keeping the reading that adds up better (status:done)
  - Evidence: same test; standalone server with the real June 2022 PDF: the local stub's reading was off by $765.61, the better stub's added up and was staged (5 entries).
- [x] T04: `GET /statements/:id/readings`, `POST …/read`, `PUT …/reading` and staging again (status:done)
  - Evidence: standalone run: choosing the local reading staged 2 entries with the warning; reading again with `better` staged 5 again, automatically.
- [x] T05: Desktop Readings view (status:done)
  - Evidence: `statementCompare.test.ts` (5 tests); headless chromium with the server's real responses: columns, pairing, cash sentence, `PUT` with the reading id; screenshot checked.
- [x] T06: Validation and cleanup (status:done)
  - Evidence: `cargo test` ai 21, maia-read 70, maia 383; desktop `tsc`, vitest 309; `cargo check -p maia-ui`; the Nix module renders `statement_extraction_better`. Context: `statements/pdf-readings.md`, overview, context map.
