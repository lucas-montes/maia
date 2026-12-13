# Reading strategies

**Status:** built, except the real batch against Ollama (T08), which was not
running (2026-12-12). Delete this plan once that is done and the work is
committed; the current state is in `receipts/reading.md#strategies`,
`reading-state-machine.md` and `statements/pdf-readings.md`.

## Decisions (2026-12-12)
1. Strategies replace the reading pipelines. Settings picks the strategy that
   reads new receipts, and one for new statements; escalation (auto/button/off)
   is gone, `untilComplete` covers it.
2. Statement PDFs use strategies too.
3. Field trust stays per receipts, the same for every strategy.
4. A restart carries on with the same strategy from the step it reached.

## Tasks
- **T01 Schema.** Done: v35 (`ai_strategies`, `ai_strategy_steps`,
  `document_reads.strategy_id`, `steps_done`), converting the pipelines.
  Check: `db::tests::migration_v35_turns_the_reading_pipelines_into_strategies`.
- **T02 Settings API.** Done: `/ai/strategies`, `/ai/strategies/:id`,
  `/ai/automatic`; names unique per kind, steps checked like routes, a model in
  a strategy cannot be deleted, the automatic strategy cannot be deleted.
  Check: `handlers::ai_setup::tests::models_and_pipelines_are_changed_and_applied_at_once`.
- **T03 Runner.** Done: `run_strategy` (receipts, step by step across a batch),
  `firstrade_pdf::run` (statements), `Ai::steps`, `stops`; the machine's
  events are `Read`, `Start`, `Finished`, `Restart`, `Abandon`. Check:
  `ai_setup::tests::each_logic_stops_when_it_should`,
  `a_strategy_runs_the_steps_left`, `tests::many_receipts_are_read_step_by_step`,
  `a_reading_that_misses_too_much_is_read_again_by_a_better_model`,
  `readings_are_merged_by_field_trust`, `reading_attempts_are_recorded`.
- **T04 Endpoint.** Done: `POST /receipt-pictures/read {ids, strategy?}`,
  `POST /statements/:id/read {strategy?}`; the old `/:id/read` and
  `read-each` are gone. Check:
  `tests::reading_with_each_model_keeps_every_answer_and_the_best_is_current`
  (an `every` strategy through the endpoint; `refused` says "being read").
- **T05 Desktop Settings.** Done: Settings › Models & pipelines › Reading
  (Receipts, Statements, Match receipts). Check: headless drive with a stubbed
  invoke: adding a strategy with a one-model step and a two-step route sends
  the right `POST /ai/strategies`.
- **T06 Desktop Read menu.** Done: Read ▾ (`ui/menu.ts`) on the receipts list's
  ticked bar, the receipt page and the statement's readings. Check:
  `ui/menu.test.ts`, `lib/aiSetup.test.ts`; headless drive: choose, confirm,
  `POST /receipt-pictures/read {ids, strategy}`.
- **T07 Open questions.** Done as decided above; restart carry-on checked by
  `tests::a_resumed_read_carries_on_from_the_step_it_reached`.
- **T08 Validation and cleanup.** Server, read crate, desktop tsc and vitest,
  src-tauri check, context updated: done. Left: a real batch against Ollama
  (it loads each model once, then unloads it), then delete this plan.
