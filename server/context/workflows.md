# Event log and workflows

All background work in the server is a **workflow**: triggers, conditions and
steps that react to the **event log** and the clock. Decisions:
[decisions/0001-event-log-and-workflows.md](decisions/0001-event-log-and-workflows.md).
"Task" stays the phone's to-do; "workflow" is background work.

```mermaid
flowchart LR
  W[writers: handlers, matchers, readers, watchers] -->|same tx| E[(events)]
  E --> X[engine]
  C[clock, 30 s tick] --> X
  X -->|cursor per workflow| R[workflow_runs]
  R --> S[steps]
  S --> W
  E --> H[History: per item + global]
  S --> G[(suggestions)] --> U[desktop: accept / reject] --> W
```

## Event log (`src/events/`, v40)

- `events (seq, id, at, kind, class change|signal, subject_table,
  subject_id, actor_kind rule|model|user|system, actor, run_id,
  suggestion_id, before_json, after_json, data_json, undone_at)`; `kind` is
  `<subject>.<verb>`. `event_cursors (consumer, last_seq)`.
- `publish(conn, &Event, at) -> seq`, written in the writer's own
  transaction (`Event::change(kind, table, id, actor_kind)` /
  `Event::signal(kind)`; builders `.by .run .suggestion .before .after .data
  .about`). `since`, `last_seq`, `cursor/advance/drop_cursor`,
  `notified()` (wakes on publish, which may come just before the commit).
- **Change** events are kept forever and are the history (v41 backfilled
  `receipt_effects` and `product_facts`). **Signal** events are pruned after
  `app_settings.signal_retention_days` (default 30), only once every cursor
  has passed them (`prune`, step `prune_events`).
- State stays in its own tables; events explain changes and wake workflows.
  No event sourcing; undo goes through the item's routes.

| Kind | Class | Published by |
|---|---|---|
| `receipt.uploaded` | signal | upload (`handlers/receipt_ocr.rs`) |
| `receipt.read`, `statement.read` | signal | `reads::apply` on a finished read |
| `receipt.effect`, `receipt.confirmed`, `receipt.reopened`, `receipt.deleted`, `receipt.linked`, `receipt.unlinked` | change | `matching/effects.rs`, `receipt_confirm.rs`, `receipt_delete.rs`, `receipt_links.rs` |
| `product.created`, `.changed`, `.linked`, `.unlinked`, `.merged`, `.line_linked`, `.line_unlinked` | change | `matching/catalog.rs` (a fact is an event with its id) |
| `ingredient.created`, `.changed`, `.deleted` | change | `handlers/push.rs`, `handlers/lookup.rs` |
| `statement.imported`, `transaction.added` | change | `statements/store.rs` import |
| `file.appeared`, `file.changed` | signal | statements and notes watchers |
| `workflow.finished` | signal | engine, `data: {workflow, changed}` |
| `product.asked` | signal | `match_model`, `data: {fingerprint, model}` |
| `suggestion.accepted`, `suggestion.rejected` | change | `/suggestions` |
| `stage.<name>` | signal | document pipeline stages (`plans/document-pipeline.md`) |

**History** (desktop System › History, `maia_read::history`) is a query over
the log: per item and global, Changes and What happened (signals), Undo where
the server can. See [desktop/ui.md](desktop/ui.md).

## Workflows (`src/workflows/`, v42)

- `workflows (id, name, enabled, triggers_json, conditions_json, steps_json,
  settings_json, seeded, …)`; `workflow_runs (id, workflow_id, trigger
  manual|daily|every|event|workflow, event_from, event_to, started_at,
  ended_at, state running|done|failed|cancelled, tries, summary_json,
  error)`. v43 copied the old `scheduled_runs` into it.
- **Step** (`Step` trait): `name`, `title`, `description`,
  `settings_schema`, `run(Ctx, settings) -> Outcome {changed, summary}`;
  registered once in `Registry::builtin()`. Settings are checked against the
  schema (`workflows::check`, a subset of JSON Schema).
- **Triggers** (JSON tagged by `kind`): `daily {start, end}` (once each time
  the window opens, while open), `every {minutes}` (counted from the last
  such run, so a new one runs at once), `event {kinds}`, `workflow
  {workflow, changedOnly}`. Run now (`manual`) ignores triggers and
  conditions and runs a disabled workflow too.
- **Conditions:** `window`, `cloudCallsLeft {models}` (hold a run back;
  its events wait), `fieldEquals`/`fieldContains {field, value}`,
  `notLocked` (events failing them are passed over).
- **Engine** (`engine.rs`, `AppState.workflows`): wakes on publish and on a
  30 s tick; one run per workflow, at most 2 at once; a run takes every
  pending event (at most 200). Delivery is at least once: an enabled
  workflow with an event or workflow trigger keeps a cursor
  (`workflow:<id>`), advanced only when its run ends well, so steps are
  idempotent. A failed run is tried again after 60 s, doubling, up to
  `settings.maxTries` (default 3, at most 20); a run still `running` at
  start is failed and retried. A run that ends well publishes
  `workflow.finished`, unless it changed nothing and no workflow follows it
  regardless.
- **Seeding** (`workflows::seed` at startup, plus migrations for the reading
  ones): made once, then edited in the desktop; a seeded workflow can be
  turned off but not deleted (`409`).

| Workflow | Trigger | Steps |
|---|---|---|
| Read what is left (`read-what-is-left`) | daily window (default 02:00) | `read_receipts`, `read_statements` |
| Read new receipts (`read-new-receipts`) | `receipt.uploaded` | `read_receipt` |
| FX rates (`fx-rates`) | every `fx.interval_hours` (seeded on per `fx.enabled`) | `fetch_fx_rates` |
| Housekeeping (`housekeeping`) | every day | `prune_model_errors`, `prune_events`, `prune_runs` |
| Due tasks (`due-tasks`) | every minute | `notify_due_tasks` |
| Import statements (`import-statements`) | `file.appeared` + every 15 min | `import_statement_file` |
| Mirror notes (`mirror-notes`) | `file.appeared`/`file.changed` + every 15 min; on only with a notes folder | `mirror_note` |
| Match a read receipt (`match-read-receipt`) | `receipt.read` | `match_rules`, `match_other_stores`, `match_likeness`, `matching_coverage` |
| Match after an import (`match-after-import`) | `statement.imported` | `match_rules`, `payments_missed`, `matching_coverage` |
| Nightly matching (`nightly-matching`) | Read what is left finished | the matching steps, `match_model`, `lookup_openfoodfacts`, `matching_coverage` |

Step details: reading in [receipts/reading.md](receipts/reading.md),
matching and suggestions in [receipts/suggestions.md](receipts/suggestions.md),
the watchers in [overview.md](overview.md). `prune_runs` deletes runs older
than the signal retention that changed nothing and handled no events,
keeping each workflow's latest per trigger and any a change event names.

## API and desktop

- `GET/POST /workflows`, `GET/PUT/DELETE /workflows/:id`, `POST
  /workflows/:id/run` (`202`; `409` while running or asked), `GET
  /workflows/:id/runs`, `GET /workflow-steps`. Reads in
  `maia_read::workflows`. A `400` says where (`steps[0].settings.limit …`).
- Desktop System › Workflows (`views/workflows.ts`): list, a workflow's
  triggers, conditions and steps (settings forms from the schemas), Run now,
  runs with their summaries and events. The form explains each part and each
  trigger or condition kind under its row; the texts are `TRIGGER_KINDS`,
  `CONDITION_KINDS` and `PART_HELP` in `lib/workflows.ts`, which must follow
  the engine. **What a workflow can use** (`#/workflows/steps`, linked from
  the list and the form) lists every trigger kind, event kind, condition kind
  and step from `GET /workflow-steps`, with its settings and the workflows that
  use it. "Read what is left" carries **Cloud calls a day** under its runs
  (`views/ai/cloudCalls.ts`); there is no AI page for it.

## Known gaps

- At most 2 runs at once: while two long runs overlap, Due tasks waits and
  a notification can come late.
- Statement imports made by a run do not carry its run id.
- Runs started by events that changed nothing are not pruned (a few a day).
- `openapi.rs` documents no paths; the workflow routes are not in it.
