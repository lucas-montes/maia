# Scheduled reading

**Status:** built and tested against stub models (2026-12-18); left: one real
run against the configured models, then delete this plan. The current state
is in `receipts/reading.md#the-days-cloud-budget`, `#scheduled-reading`,
`reading-state-machine.md`, `desktop/ui.md`, and the 2026-12-18 decision in
`context-map.md`.

## Decisions (2026-12-18)
1. Reading on arrival is unchanged; the schedule is a sweep on top.
2. It reads `Failed`, `NeedsReview` and never-read receipts and statement PDFs;
   not busy, settled, confirmed, or statements whose final the user fixed.
3. A scheduled strategy per kind, apart from the one for new documents; none
   = that kind is not swept.
4. Once per strategy until its steps change; a failing one up to N tries (3);
   a try lost to the budget is not counted.
5. A daily window, local time (02:00–06:00 by default); Run now outside it.
6. Daily cloud limits, every caller counted (changed 2026-12-19 from one
   global budget): per service (the host, 20 unless set) and per model (none
   unless set); no total. Past one, that model is refused until midnight (not
   a cool-down).
7. After a run: matching, a desktop notification and the Overview line.
8. Models, strategies and the schedule moved to an AI sidebar group.

## Where it differs from the first plan
- "Steps changed" is a fingerprint of the strategy's logic and steps
  (`Strategy::fingerprint`), not a `revision` column.
- An OpenAI-style server's `json_object` retry is part of one call, counted
  once.
- The `/ai/*` routes are not in `openapi.rs` (none of them are).

## Tasks
- **T01 Schema (v37).** Done: `ai_call_counts`, `scheduled_attempts`,
  `scheduled_runs`, defaults. Check: `db::tests::migration_v37_adds_scheduled_reading`;
  v38 `migration_v38_limits_cloud_calls_per_service_and_model`.
- **T02 Cloud limits per service and model.** Done: `ai::Budget` with
  `ai::Limits`, `Model::spend`/`affordable`, `ModelSet::with_budget`,
  `cloud_budget::Ledger`, `PUT /ai/services/:service`, `callsPerDay` on
  models, the Test button counted. Check: `ai` `budget::tests`,
  `tests::a_used_up_budget_skips_cloud_models_and_local_ones_still_answer`,
  `tests::the_days_cloud_calls_survive_a_restart_and_limits_come_from_the_settings`,
  `the_scheduled_reading_is_set_and_run_from_the_desktop`, `views/ai/ai.test.ts`.
- **T03 Selection.** Done: `scheduled_reading::eligible`, `receipts`,
  `statements`. Check: `scheduled_reading::tests`.
- **T04 Runner.** Done: `start`, `run`, the window tick, notification,
  matching. Check: `tests::the_scheduled_reading_reads_what_is_left_once_per_strategy`.
- **T05 API.** Done: `GET/PUT /ai/schedule`, `POST /ai/schedule/run`, `GET
  /ai/schedule/runs`; a scheduled strategy cannot be deleted. Check:
  `handlers::ai_setup::tests::the_scheduled_reading_is_set_and_run_from_the_desktop`.
- **T06 Desktop AI group.** Done: `views/ai/`, nav, routes; Settings has no
  AI section. Check: `pnpm test` (nav test), headless drive.
- **T07 Scheduled reading page + Overview.** Done: `views/ai/schedule.ts`,
  `maia_read::overview::last_scheduled_run`, `dashboard.ts`. Check:
  `views/ai/ai.test.ts`, `overview::tests::the_overview_carries_the_last_scheduled_run`,
  headless drive (form PUT, Run now, Overview line).
- **T08 Validation and cleanup.** Done except the real run: server, `ai`,
  `maia-read` and desktop tests pass, `maia-ui` builds, context updated.
  Left: choose a scheduled strategy, Run now against the real models, check
  the summary and the budget count, then delete this plan.
