# Workflows, events and matching

**Status:** in progress. T01–T11 done (2026-12-29); next T12.

One event log that every part of the server writes to, and **workflows**
(triggers + conditions + steps) that react to it. On top of these: a
history of every change, receipt lines that carry their package size,
products matched to ingredients and categories by a sweep, and price pages
that also show products without an ingredient.

"Workflow" is the name for background work. "Task" stays the phone's to-do.

## Why (live database, 2026-12-29)

- **Background work is six loops**, each with its own timer and its own
  idea of a run: scheduled reading (`scheduled_reading.rs`, `scheduled_runs`),
  FX rates (`fx.rs`), model-error pruning (`model_errors.rs`), the due-task
  notifier (`notifier.rs`), and the statements and notes folder watchers
  (`statements/watch.rs`, `notes_mirror/watch.rs`). Receipt reading on
  arrival is a fire-and-forget `tokio::spawn` (`handlers/receipt_ocr.rs`).
  Adding a trigger or a capability means another loop.
- **History is split** between `receipt_effects` (per receipt, before/after,
  source, undo) and `product_facts` (source, reference). Neither records
  which model, which run, or what led to the change, and links made on the
  product page are not effects.
- **Products:** 471 live. 335 have a category, all set by hand (`manual`
  facts), so saving works. The 136 without one are mostly products made
  automatically before 2026-12-14, and nothing fills categories in by
  itself. 1 product has an ingredient, 0 have a package size, 0 have a
  brand. `ingredient_prices` has 5 rows.
- **Receipt lines:** 1,536 sightings, 1,037 with no unit, 127 sold by weight
  or volume. Receipts rarely print a size, and French shops cut names to
  20 characters. Misread example: "CARSKA MJE.S-BUDGET 1 kg" saved as 1 kg
  sold by weight at 2.99, when it is a 1 kg package.
- **Transactions:** the rules already run after every reading and every
  statement import (`matching::run_all`). They link only when one candidate
  passes the strict tests. 62 of 248 read receipts have no transaction.

## Decisions

Fixed (asked 2026-12-29):
1. **One event log, persisted.** `events` is append-only in SQLite. A change
   and its event are written in the same database transaction. Each
   workflow keeps a cursor, so an event is never missed across restarts, and
   a failed reaction is retried (at-least-once delivery: steps are
   idempotent).
2. **The history is the same log.** A *change* event carries the actor
   (`rule`, `model`, `user`, `system`), the model or rule name, the workflow
   run, the suggestion it came from, and before/after. Per-item history and
   the global History page are queries over it. *Change* events are kept
   forever. *Signal* events (a file appeared, a reading finished) are pruned
   after a set time, but only once every cursor has passed them.
3. **State stays in its tables.** `document_reads`, `products`,
   `receipt_effects`, `product_facts` and the rest keep deciding state, and
   their writers also publish events. Events explain changes and trigger
   workflows. No event sourcing. Undo keeps going through today's routes.
4. **Steps live in code and are combined in the desktop.** Each capability
   is one Rust step, registered once with a settings schema. A workflow
   combines triggers, conditions and steps from the desktop, the way reading
   strategies are set up today. Adding a capability means writing one step.
5. **Triggers:** a schedule (a daily window, or every N minutes/hours), data
   events (by kind, with simple filters), another workflow finishing (or
   finishing having changed something), and Run now. Watched folders are
   not a separate trigger: the watcher publishes a `file.appeared` event.
6. **Everything moves onto it:** the scheduled reading, reading on arrival,
   FX rates, error pruning, the notifier, and both folder watchers.
7. **Matching suggests, except sure rules.** Today's rules stay automatic
   (learned names, the strict transaction link), and so does *the same
   barcode on a linked product at another store*. Everything else (brand and
   name, likeness, models, Open Food Facts) is a suggestion to accept or
   reject. A rejection is remembered and never suggested again.
8. **Foundation first:** events, then workflows, then moving the existing
   loops, then receipt package sizes, then matching, then prices.
9. **Price pages include products** without an ingredient.

Open, with the default this plan builds:
- **Where the pages go.** Default: a new **System** sidebar group holding
  Workflows and History. The AI group keeps Models and Strategies, and
  Scheduled reading becomes a workflow.
- **Conditions.** Default: a fixed set (inside a time window, the daily cloud
  limits allow it, event field equals/contains, the item is not
  locked/confirmed). No expression language.
- **Concurrency.** Default: one run per workflow at a time, at most 2
  workflows running at once, and model calls still wait for the call slots
  they use today.
- **Signal retention.** Default: 30 days, the same as model errors.
- **Products on the price pages.** Default: the Ingredients list gets a
  "Products without an ingredient" filter showing their prices (per 100 g or
  per litre when a package size or weight is known, otherwise per item as
  printed, marked as not comparable). Price comparison ranks by nutrient,
  which these products lack, so it only shows a count of them, linked to
  that filter.
- **Auto-applying more.** Default: no. T17 measures how often each kind is
  accepted, so this can be decided later on evidence.

## Model

```mermaid
flowchart LR
  W[writers: handlers, matchers, readers, watchers] -->|same tx| E[(events)]
  E --> X[engine]
  C[clock] --> X
  X -->|cursor per workflow| R[workflow_runs]
  R --> S[steps]
  S --> W
  E --> H[History: per item + global]
  S --> G[(suggestions)] --> U[desktop: accept / reject] --> W
```

Tables (v39 is the live schema; this plan adds v40–v47; all are built (v45 package sizes, v46 suggestions, v47 the Open Food Facts search cache)):
- `events (seq INTEGER PRIMARY KEY, id, at, kind, class change|signal,
  subject_table, subject_id, actor_kind rule|model|user|system, actor,
  run_id, suggestion_id, before_json, after_json, data_json, undone_at)`,
  indexed by `(subject_table, subject_id, seq)` and `(kind, seq)`;
  `kind` is checked as `<subject>.<verb>`. `event_cursors (consumer,
  last_seq)`: one per consumer (a workflow uses its id), owned by the log
  so pruning can see them. (v40, built)
- `workflows (id, name, enabled, triggers_json, conditions_json, steps_json,
  settings_json, seeded, created_at, updated_at)`;
  `workflow_runs (id, workflow_id, trigger, event_from, event_to,
  started_at, ended_at, state running|done|failed|cancelled, tries,
  summary_json, error)`, which replaces `scheduled_runs` (its rows are
  copied over). A workflow's cursor is its `event_cursors` row
  (`events::cursor/advance`), dropped with the workflow. (v42)
- `suggestions (id, kind, target_table, target_id, value_json, confidence,
  reason, origin rule|likeness|model|openfoodfacts, model, fingerprint,
  state open|accepted|rejected|stale, run_id, created_at, decided_at)`,
  with one open suggestion per (kind, target, value). (v46)

Event kinds to start with (a name is `<subject>.<verb>`):

| Kind | Class | Published by | Task |
|---|---|---|---|
| `receipt.uploaded` | signal | `handlers/receipt_ocr.rs` upload | T08 |
| `receipt.read`, `statement.read` | signal | `reads::apply` on `Finished` (a statement's subject is `document_reads`/its hash) | T02 |
| `receipt.effect` | change | `matching/effects.rs` (store, transaction, line price) | T02 |
| `receipt.confirmed`, `receipt.reopened`, `receipt.deleted` | change | `handlers/receipt_confirm.rs`, `receipt_delete.rs` | T02 |
| `receipt.linked`, `receipt.unlinked` | change | `receipt_links.rs` | T02 |
| `product.created`, `product.changed`, `product.linked`, `product.unlinked`, `product.merged`, `product.line_linked`, `product.line_unlinked` | change | `matching/catalog.rs`: a fact is an event with its id | T02 |
| `ingredient.created`, `ingredient.changed`, `ingredient.deleted` | change | `handlers/push.rs` (only when a value changed), `handlers/lookup.rs` import | T02 |
| `statement.imported`, `transaction.added` | change | `statements/store.rs` import (both statement import routes) | T02 |
| `file.appeared`, `file.changed` | signal | statements and notes watchers | T10 |
| `workflow.finished` | signal | engine, about `workflows`/id, `data: {workflow, changed}` | T04 |
| `product.asked` | signal | `match_model`, about `products`/id, `data: {fingerprint, model}` | T15 |
| `suggestion.accepted`, `suggestion.rejected` | change | suggestions API | T13 |
| `stage.<name>` | signal | document pipeline stages (`document-pipeline.md` T04) | T11 |

Steps to start with (one Rust step each, registered in `src/workflows/`):

| Step | Wraps | Task |
|---|---|---|
| `read_receipts`, `read_statements` | `scheduled_reading::receipts/statements` | T07 |
| `read_receipt` | the reading on arrival (statement PDFs are read inside `import_statement_file`, T10) | T08 |
| `fetch_fx_rates`, `prune_model_errors`, `prune_events`, `prune_runs`, `notify_due_tasks` | `fx.rs`, `model_errors.rs`, `events`, the engine's runs, `notifier.rs` | T09 |
| `import_statement_file`, `mirror_note` | `statements/watch.rs`, `notes_mirror/watch.rs` | T10 |
| `match_rules`, `match_other_stores`, `match_likeness`, `payments_missed` | `matching::run_all`, new | T14 |
| `match_model` | `receipt_matching` route | T15 |
| `lookup_openfoodfacts` | `openfoodfacts.rs` | T16 |

Seeded workflows (made once and editable; `seeded` marks them):

| Workflow | Trigger | Steps | Task |
|---|---|---|---|
| Read what is left | the scheduled reading's daily window | `read_receipts`, `read_statements` | T07 |
| Read new receipts | `receipt.uploaded` | `read_receipt` | T08 |
| FX rates | every `fx.interval_hours` | `fetch_fx_rates` | T09 |
| Housekeeping | daily | `prune_model_errors`, `prune_events`, `prune_runs` | T09 |
| Due tasks | every minute | `notify_due_tasks` | T09 |
| Import statements | `file.appeared` in the statements intake; also a periodic backstop | `import_statement_file` | T10 |
| Mirror notes | `file.appeared`/`file.changed` in the notes folder; also a backstop | `mirror_note` | T10 |
| Match a read receipt | `receipt.read` | `match_rules`, `match_other_stores`, `match_likeness` | T17 |
| Match after an import | `statement.imported` | `match_rules`, `payments_missed` | T17 |
| Nightly matching | "Read what is left" finished | every matching step | T17 |

## Tasks

Every check runs inside `direnv exec .` (openssl needs the dev shell).
Server: `cd server && cargo test`; `maia-read`: `cargo test -p maia-read`;
desktop: `cd desktop && pnpm test`; `maia-ui` build:
`cd desktop && pnpm tauri build --no-bundle` or the flake's `maia-desktop`.
Clippy fails on utoipa-swagger-ui: report it, rely on build and test
warnings. A copy of the live DB: `sqlite3 /var/lib/maia/maia.db ".backup
<scratch>/maia.db"`, then the standalone server with a temp config (see the
run-the-server-standalone memory). Record each task's evidence (test names,
counts) under the task when it is ticked.

### Phase 1: events and history

- [x] **T01 Event log.** `src/events/`: the v40 table, `publish(tx, Event)`,
  `since(seq, kinds)`, retention (`change` kept; `signal` pruned after N
  days once every cursor has passed it), and a `tokio::sync::Notify` that
  wakes listeners.
  - Boundaries: `db.rs` migration and `src/events/` only. No writer
    publishes yet, and behaviour is unchanged.
  - Done when: `db::tests::migration_v40_adds_events` passes on a fresh DB
    and on a copy of the live DB; unit tests cover publish inside a rolled
    back transaction (no event), ordering by `seq`, and pruning that keeps
    signals a cursor has not passed.
  - Verify: `cargo test events::` and the migration test; `maia migrate`
    on the live-DB copy, then `SELECT count(*) FROM events` is 0.
  - Evidence (2026-12-29): `cargo test` 493 passed, 0 failed (8
    `events::tests`, `db::tests::migration_v40_adds_events`, which also
    runs v40 twice and rejects a kind without a dot). Live-DB copy:
    `maia migrate` v39 → v40, `events` 0 rows, `event_cursors` 0 rows.
  - As built: `publish(conn, &Event, at) -> seq` (`Event::change(kind,
    table, id, actor_kind)` / `Event::signal(kind)`, builders `.by .run
    .suggestion .before .after .data .about`), `since(conn, seq, kinds,
    limit)`, `last_seq`, `cursor/advance/drop_cursor`, `prune(conn, now)`,
    `retention_days` (`app_settings.signal_retention_days`, default 30).
    `notified()` wakes on publish, which can come just before the commit:
    the engine (T04) must look again shortly when a wake finds nothing.
- [x] **T02 Writers publish.** The change and signal events marked T02 in
  the event-kinds table, each written in the writer's own transaction.
  Manual edits through the API have actor `user`; a model's decision has its
  name in `actor`. Backfill: one change event per existing `receipt_effects`
  row and per `product_facts` row, at their original times.
  - Boundaries: one extra `publish` per writer plus the backfill migration.
    Nothing else in the writers changes.
  - Done when: every server test passes unchanged; a test per writer finds
    its event, rolled back with a failed change; the backfill count equals
    effects + facts.
  - Verify: `cargo test`; on the live-DB copy, compare `SELECT count(*)
    FROM events` with the effects + facts counts and record both.
  - Evidence (2026-12-29): `cargo test` 499 passed, 0 failed; no existing
    assertion changed. New: `catalog::tests::every_change_to_a_product_is_an_event_in_its_transaction`
    (incl. a rolled-back `set_fields` leaving no event),
    `…::a_line_put_on_a_product_or_taken_off_is_an_event_of_the_product`,
    `effects::tests::an_effect_is_an_event_with_its_id_and_its_undo_and_model_follow`,
    `receipt_links::tests::a_link_and_an_unlink_are_events_of_the_receipt`,
    `reads::tests::a_reading_that_ends_is_a_signal`,
    `db::tests::migration_v41_backfills_effects_and_facts_as_events`; event
    assertions added to `push_ingredient_idempotent`,
    `confirm_then_reopen_round_trips_the_image`,
    `confirming_twice_is_a_conflict_not_a_second_move`,
    `deleting_a_receipt_undoes_only_what_was_chosen`,
    `a_delete_that_cannot_undo_something_changes_nothing` (409: no event),
    `high_confidence_pair_imports_as_one_transfer`,
    `an_unchanged_statement_with_an_imported_entry_is_a_no_op`. Live-DB
    copy, v39 → v41: 500 effects + 806 facts = 1,306 events (471
    `product.created`, one per live product); a second migrate adds none.
  - As built: the backfill is v41, so workflows are v42, the scheduled
    reading's move v43 (T07) and suggestions v46 (v45 package sizes, T12; v44 seeds "Read new receipts", T08). An effect's or a fact's event has the row's id; an undone effect
    stamps `events.undone_at` (`effects::mark_undone`/`undo_events`), and
    `effects::tag_model` names the model on its events. Sources map to
    actors in `Event::change_by_source` (`manual` user, `ai` model, `auto`/
    `receipt` rule, anything else system named by it). Re-linking a product
    to another ingredient is one `product.linked` with the old one as
    `before`. Not covered: transactions pushed by the phone and drafts made
    by the matcher publish no `transaction.added` (only statement imports
    do); add them when a workflow needs them.
- [x] **T03 History API and desktop.** `maia-read` queries and `GET
  /history?subject=&kind=&actor=&model=&from=&to=&page=&perPage=`, `GET
  /history/:table/:id`. Desktop: a History section on the receipt, product,
  ingredient, store and transaction pages, and a paged global History page
  (System group) filtered by kind, actor, model and date. Undo where
  today's routes allow it, through those routes.
  - Boundaries: reads in `maia-read`; no new undo logic in the server; the
    desktop's `ui/` parts only.
  - Done when: `maia-read` tests for both queries and their filters;
    `pnpm test`; a headless drive (stubbed invoke) shows the per-item section
    and the global page with filters and paging.
  - Verify: the drive's screenshots; `GET /history` on the live-DB copy
    returns the backfilled events newest first.
  - Server half done (2026-12-29): `maia_read::history::{list, of_item}`
    (`Filter`: `subject`, `kind` exact or `product.` for a subject's kinds,
    `actor`, `model`, `from`, `to`, `class` change (default) | signal | all,
    `page`, `perPage`; `Page` has `total`, `rows` with `subjectLabel`, and
    every `kinds`/`models` for the filters). An item's history also holds a
    receipt effect that targets it, a product line taken from a receipt
    (on the receipt), and a product merged into another (on the one merged
    away). Routes `GET /history`, `GET /history/:table/:id` (`handlers/history.rs`;
    400 for another table or an unknown filter). Evidence: `maia-read`
    `history::tests` (4), `tests::the_history_routes_list_the_log_and_one_items_part_of_it`;
    workspace tests all pass. Live-DB copy on the standalone server:
    `GET /history` total 1,306, newest first with shop/product names;
    `/history/products/<linked product>` 2 events, `/history/stores/<store>` 43.
  - Desktop design, round 16 on the canvas (page `r16`), decided
    2026-12-29: History in a new System group under AI; Undo kept where a
    route already does it (receipt store/transaction/price effects, a
    product's ingredient link); a change opens on its own page
    (`#/history/<event id>`: before/after per field, who, the run, what
    Undo does, the changes made with it) with Back to History and the path
    returning to the list as it was, Previous/Next walking it; History has
    two sections, Changes and What happened (signals, kept 30 days); a
    phone change says "on the phone" (`data.from = "phone"` on ingredient
    pushes, built). Item pages get a History section (6 rows a page). Still
    open: whether a receipt's History replaces its current list of changes;
    until decided the list stays and History is added.
  - Desktop half done (2026-12-29). Reads: `maia_read::history::event` (one
    change and the changes of the same run or moment on its item), and on
    every entry `undo` (the route, while it stands: a receipt effect not
    undone; a product.linked still the product's latest link) and the other
    item it is about (`otherTable`, `otherId`, `otherLabel`: an effect's
    target, a price's ingredient, a learned name's store, a linked
    ingredient or transaction). Tauri commands `list_history`,
    `item_history`, `get_history_event`; Undo goes through
    `matching_request`. Pages as in `context/desktop/ui.md` (History row).
    Not built: a transaction History section (transactions have no item
    page; rows open in place). Evidence: `maia-read` `history::tests` (5,
    with undo and names); workspace tests pass (lib 500, read 75);
    `pnpm test` 52 files, 417 tests (`lib/history.test.ts` 11); headless
    drive on the live-DB copy's `/history` rows: 20 rows of 1,306, page 3
    kept after opening a change and Back, Next walks the list, Undo dialog
    then the effect's undo route, What happened rows and note; product page
    History section opens a change whose Back returns to the product. The
    receipt pane's "Every change" section is type-checked, not driven.

### Phase 2: workflows

- [x] **T04 Engine and step registry.** `src/workflows/`: the `Step` trait
  (name, settings JSON schema, `run(ctx, input) -> Outcome {changed,
  summary}`), one registry, the v42 tables, and the engine loop. It wakes on
  `Notify` and on a 30 s tick, works out which triggers fired (schedule,
  event kinds past the cursor, a workflow finishing), checks conditions,
  starts runs within the concurrency limits, advances the cursor only after
  a run commits, and retries a failed run with backoff up to N tries. A run
  still `running` when the server starts is marked failed and retried.
  - Boundaries: `src/workflows/`, `db.rs`, the spawn in `server.rs`. No
    existing loop moves; tests use test steps only.
  - Done when: unit tests cover each trigger kind, each condition,
    at-least-once delivery across a simulated restart, retries and their
    cap, the concurrency limits, and a chain A → B that runs B only when A
    changed something.
  - Verify: `cargo test workflows::`; on the live-DB copy, the server
    starts with the engine and an empty `workflows` table and does nothing.
  - Evidence (2026-12-29): `cargo test workflows::` 15 passed
    (`workflows::tests`: event trigger + cursor + off/on, field conditions,
    `notLocked`, every N minutes, daily window incl. across midnight, window
    condition holding events back, `cloudCallsLeft` (pure and with no cloud
    model), Run now, retries with doubling backoff and the cap then passing
    over, a retry that ends well, an unknown step, a restart mid-run, at most
    2 at once and one per workflow, chain A → B on `changedOnly`);
    `db::tests::migration_v42_adds_workflows`. Workspace: lib 516 passed,
    `maia-read` 75. Live-DB copy: `maia migrate` v39 → v42 (1,306 events);
    `serve` for 75 s (two ticks): 0 `workflow_runs`, 0 `event_cursors`,
    still 1,306 events, no warnings.
  - As built: `src/workflows/mod.rs` (types, `Registry`, `all`/`save`),
    `engine.rs` (`Engine` in `AppState.workflows`, `tick(state, now)` is one
    pass, `spawn`, `recover`, `keep_cursor`), `tests.rs`.
    `Step { name, settings_schema, run(Ctx, settings) -> StepFuture }`; `Ctx`
    has the `AppState`, workflow and run ids, the trigger and the events.
    `Registry::builtin()` is empty until T07. JSON (camelCase, tagged by
    `kind`): triggers `daily {start,end}`, `every {minutes}`, `event
    {kinds}`, `workflow {workflow, changedOnly}`; conditions `window
    {start,end}`, `cloudCallsLeft {models}` (any listed cloud model, or any
    when empty, still affordable; holds with none), `fieldEquals`/
    `fieldContains {field, value}` (dotted path into the event as the API
    shows it), `notLocked` (confirmed receipt or locked reading). Event
    conditions pass over the events that fail them (the cursor moves, no
    run); `window`/`cloudCallsLeft` hold a run back and its events wait.
    Run now (`Engine::request`, `false` while running or asked) ignores
    triggers and conditions and runs a disabled workflow too. A run's
    `trigger` is `manual`, `daily`, `every`, `event` or `workflow`; a run
    takes every pending event (at most `Limits::batch`, 200) whatever started
    it. Only an enabled workflow with an event or workflow trigger keeps a
    cursor (`workflow:<id>`, made at the last event when missing), so a
    disabled one holds back no pruning and starts from when it is turned on.
    A failed run is the same row tried again (`tries`+1, same
    `event_from..event_to`) after 60 s doubling, up to `settings.maxTries`
    (default 3, at most 20); then its events are passed over. Steps run in
    their own task (a panic fails the run). Every run that ends well
    publishes `workflow.finished`: an every-minute workflow (T09's due tasks)
    would add 1,440 signals a day to What happened; since T09 a run that
    changed nothing publishes none unless a workflow follows it whatever it changed. T07's copy of
    `scheduled_runs` took v43; suggestions are v46 (v45 is T12, v44 is T08).
- [x] **T05 Workflows API.** `GET/POST /workflows`, `GET/PUT/DELETE
  /workflows/:id`, `POST /workflows/:id/run`, `GET /workflows/:id/runs`,
  `GET /workflow-steps` (the registry and each step's settings schema).
  Settings are checked against the step's schema; a seeded workflow can be
  disabled but not deleted. Reads in `maia-read`, in the OpenAPI document.
  - Boundaries: handlers, `maia-read`, `openapi.rs`.
  - Done when: handler tests cover create, edit, an invalid setting,
    deleting a seeded one (`409`), Run now (`202`, `409` while running), and
    the runs list paged.
  - Verify: `cargo test handlers::workflows`; the routes listed in
    `/openapi.json` on the standalone server.
  - Evidence (2026-12-29): `cargo test workflows` 24 passed: 6
    `handlers::workflows::tests` (create and edit, 10 refusals with where,
    seeded/followed/running delete `409` and a delete taking its runs and
    cursor, Run now `202` then `409` asked and running, runs paged, steps),
    2 `workflows::check::tests`; `maia-read` `workflows::tests` (2).
    Workspace: lib 524, `maia-read` 77. Standalone server on the live-DB
    copy: `GET /workflow-steps` (no steps yet), `GET /workflows` empty page,
    `POST` with an unknown step `400` with why, `404` for an unknown id on
    get, runs, run and delete; no warnings.
  - Not done: the OpenAPI document. `openapi.rs` lists no path at all
    (`paths()` is empty), so there is nothing to add these to; documenting
    the API is its own piece of work.
  - As built: reads `maia_read::workflows::{list, get, runs}` (`Paging`
    `page`, `perPage` 50 by default, at most 500; `Page {total, page,
    perPage, rows}`; a workflow carries `lastRun`; triggers, conditions,
    steps and settings as stored JSON). Handlers `handlers/workflows.rs`.
    Body `{name, enabled?, triggers?, conditions?, steps, settings?}`, the
    same for `PUT` (replaces it all; `seeded` and `createdAt` kept). Checks
    (`workflows::check`): a name, at least one step, steps known, step
    settings against the step's schema (a subset of JSON Schema: `type`,
    `properties`, `required`, `additionalProperties: false`, `items`,
    `enum`, `minimum`, `maximum`, `minLength`), `HH:MM` times, `every`
    ≥ 1 minute, event kinds `subject.verb`, a `workflow` trigger naming
    another workflow that exists, field paths, and the workflow's own
    settings (`maxTries` 1–20, nothing else). A `400` says where
    (`steps[0].settings.limit must be at most 10`). `DELETE` is `204`, `409`
    when seeded, while a run is going, or when another workflow runs after
    it. `POST /workflows/:id/run` `202 {requested: true}`.
    `GET /workflow-steps` `{steps: [{name, settingsSchema}],
    workflowSettingsSchema}`; steps have no title yet (T06 may add one to
    `Step`).
- [x] **T06 Workflows desktop.** System › Workflows: a paged list (name,
  triggers, last run and its state, enabled); a workflow page with its
  triggers, conditions and steps (each step's settings form built from its
  schema), Run now, and its runs (paged; a run shows its summary and the
  events it handled).
  - Boundaries: `desktop/src/views/workflows/`, the nav, `ui/` parts; no new
    shared part unless two pages need it.
  - Done when: `pnpm test` (nav test included); a headless drive (stubbed
    invoke) shows making a workflow from steps, editing a trigger, Run now,
    and a run's summary.
  - Verify: the drive's screenshots; `maia-ui` builds.
  - Design: round 17 on the canvas (page `r17`), decided 2026-12-29: System ›
    Workflows under History; a workflow is a large item (Edit turns its page
    into one form, option A); a run opens on its own page.
  - Evidence (2026-12-29): `pnpm test` 424 passed (7 in
    `lib/workflows.test.ts`); `pnpm build` clean; server workspace 524 +
    maia-read 78 + maia-ui 23 passed. Headless drive (stubbed invoke): the
    list (filters, On/Off row button), a workflow's page with its runs
    paged, Edit adding a daily trigger and saving the whole body, a local
    error under its field before sending, a server 400 shown under the field
    it names, a new workflow from a step posted and opened, Run now posting
    `/workflows/:id/run`, a run's page (state, next try, steps, what it was
    given, changes it made); no overflow at 1440 and 800 px.
  - As built: `views/workflows.ts` (one file, as other views), `lib/workflows.ts`
    (words, run states, the form's rows and body), `styles/workflows.css`.
    Server: `Step::title` and `Step::description` in `/workflow-steps`;
    History filter `run`; `maia_read::workflows::run_detail` (the events of
    its kinds between `event_from` and `event_to`, at most 200). Tauri:
    `list_workflows`, `get_workflow`, `list_workflow_runs`,
    `get_workflow_run`; `/workflows` and `/workflow-steps` allowed through
    `matching_request`. `mountItemPage` now snapshots the form for "leave
    without saving" after `onForm`, so fields a page adds count. A setting
    left "As the step says" is not sent. Steps must tag what they publish
    with `.run(ctx.run_id)` for a run's "Changes it made" (T07+).
- [x] **T07 Scheduled reading as a workflow.** Steps `read_receipts` and
  `read_statements` (once per strategy, `scheduled_attempts` kept). The
  seeded "Read what is left" takes the current window and strategies from
  `ai_settings`. `scheduled_runs` rows are copied into `workflow_runs`, and
  the table is dropped. AI › Scheduled reading becomes that workflow's page;
  the Overview line reads its last run.
  - Boundaries: `scheduled_reading.rs` keeps the reading logic and loses
    its loop and run bookkeeping; `GET/PUT /ai/schedule` answer from the
    workflow until the desktop no longer calls them, then go.
  - Done when: the existing `scheduled_reading::tests` and
    `tests::the_scheduled_reading_reads_what_is_left_once_per_strategy`
    pass through the workflow; the migration copies every run.
  - Verify: on the live-DB copy, the run count before and after the
    migration match; Run now on the standalone server with stub models.
  - Decided 2026-12-29: the cloud calls a day go on the workflow's page (a
    section under its runs, only on "Read what is left").
  - Evidence (2026-12-29): server 525 passed, including
    `tests::the_scheduled_reading_reads_what_is_left_once_per_strategy`,
    `the_scheduled_reading_counts_a_failed_read_as_failed` and
    `a_resting_model_is_only_asked_by_hand` run through the engine (`tick`),
    `scheduled_reading::tests`, `db::tests::migration_v43_makes_the_scheduled_reading_a_workflow`,
    `handlers::ai_setup::tests::read_what_is_left_keeps_its_strategies_and_the_budget_is_limited`;
    maia-read 77, maia-ui 23; desktop 419. Live-DB copy: 8 `scheduled_runs`
    (7 window) became 8 runs (7 `daily`), the workflow on with the receipt
    strategy, 02:00–06:00, 3 tries; the keys and the table gone. Standalone
    server: `/ai/schedule` 404, `/ai/budget` and `/workflow-steps` (strategies
    by name) answer, Run now made a done `manual` run, no warnings. Headless
    drive: AI › Scheduled reading shows the workflow (Scheduled reading lit in
    the sidebar), the strategy by name, the cloud calls; Edit offers the
    strategies by name; no overflow at 1440 and 800 px.
  - As built: `scheduled_reading::read(state, kind, strategy, tries,
    keep_going)` → `Done` (kind summary, `cloudCalls`, `stopped`, `words`);
    its loop, `AppState::scheduled`, `scheduled_runs` and the `/ai/schedule`
    routes are gone, `GET /ai/budget` added. Steps in `src/workflows/steps.rs`;
    `Ctx.workflow`; `Step::check` and `Step::settings_schema_for` (choices
    filled in for the desktop). v43 is Guarded: it seeds the workflow (off
    when no strategy was chosen) and copies the runs with words per step.
    `maia_read::ai_setup::Schedule` is gone; the window tests moved to
    `workflows::tests`. A strategy a workflow step names cannot be deleted.
    The `scheduled-reading` plan was deleted (its last item, a real-model
    run, is under Known gaps in `receipts/reading.md`).
- [x] **T08 Reading on arrival as a workflow.** An upload publishes
  `receipt.uploaded`; "Read new receipts" replaces the `tokio::spawn` in
  `handlers/receipt_ocr.rs`. The same for statement PDFs. Read ▾ and the
  restart resume stay direct calls but record a run.
  - Boundaries: the strategy runner and `reading_queue` are unchanged.
  - Done when: upload-to-read tests pass; a restart mid-read carries on
    from its step; the upload's response time is unchanged.
  - Verify: `cargo test receipt_ocr`; on the standalone server, upload a
    receipt with a stub model and see one run of "Read new receipts".
  - Receipts part built (2026-12-29), as in `receipts/reading.md#the-steps`:
    v44 seeds "Read new receipts" (on, `receipt.uploaded`, step
    `read_receipt`, its cursor at the last event); the upload publishes in
    its own transaction instead of spawning; each receipt in a run is its
    own read, as before; turned off, uploads are kept unread; Read ▾, Read
    again and the resume are recorded as runs `read`/`resume`
    (`workflows::record`, which the engine's retries ignore);
    `ReadingQueue::claim` makes one read per receipt whoever starts it. Test
    servers now run the engine. The step has no settings: the strategy is
    still the one AI › Strategies marks as reading new receipts.
  - Evidence: `cargo test -p maia` 528 passed (new:
    `reading_on_arrival_is_the_workflow_read_new_receipts`,
    `migration_v44_seeds_read_new_receipts`,
    `a_receipt_is_claimed_by_one_read_at_a_time`; the resume test checks its
    `resume` run; `receipts_wait_their_turn_to_be_read` waits for the
    settle); `maia-read` 77; desktop 419. Live-DB copy v39→v44: cursor at
    1306; an upload answered `202` in 3 ms, published seq 1307, and one run
    (`event`, done, 33 s) read it with the local models ("1 receipt read: 0
    settled, 0 to review, 1 failed": a fake picture); Run now gave "No new
    receipts to read"; Read ▾ gave a `read` run; `GET
    /workflows/read-new-receipts/runs` lists the three.
  - Decided (2026-12-29): **statement PDFs go with T10.** A PDF is read inside its import
    (`statements::run_upload` and the watcher's scan await
    `firstrade_pdf::extract`; the upload answers with the staged outcome),
    not by a spawn. Making it a workflow means the upload answers before
    the PDF is read. T10 moves the import itself onto a workflow
    (`import_statement_file`), which carries the reading.
- [x] **T09 Housekeeping as workflows.** Steps `fetch_fx_rates`,
  `prune_model_errors`, `prune_events`, `notify_due_tasks`. Seeded workflows
  keep today's intervals (`fx.interval_hours`, daily, every minute). The old
  loops go.
  - Boundaries: `fx.rs`, `model_errors.rs`, `notifier.rs` keep their logic
    and lose their loops.
  - Done when: each module's tests pass through its step; the notifier still
    fires once per crossing after a restart.
  - Verify: `grep -rn "time::interval" server/src` shows only the engine
    and the watchers' backstops.
  - Decided (2026-12-29): a run that changed nothing publishes no
    `workflow.finished` unless an enabled workflow follows it with
    `changedOnly` off (`engine::say_finished`, also for `record`); a separate
    step `prune_runs` in Housekeeping deletes runs that ended `done`, changed
    nothing and handled no events, once past the signal retention, keeping
    the latest per workflow and trigger and any a change event names.
  - Evidence (2026-12-29): `cargo test --workspace`: maia 532 passed (new
    `workflows::upkeep::tests`: `the_seeded_workflows_keep_todays_intervals_and_are_valid`,
    `fx_rates_fetch_through_the_step` (stub provider, then nothing before 6 h),
    `a_due_task_is_notified_once_across_a_restart` (one run notifies, the
    next minute's and one after a restart do not; one `workflow.finished`),
    `housekeeping_prunes_what_is_past_its_retention`; the chain test now
    also covers a follower without `changedOnly`), maia-read 77, maia-ui 23,
    ai 26. `grep -rn "time::interval" server/src`: only the two watchers'
    sweeps (the engine sleeps). Live-DB copy (v39 → v44, no new migration):
    `serve` seeded FX rates (360 min, on), Housekeeping (1440), Due tasks (1);
    each ran at start ("No new rates", "0 … deleted", "No task fell due"),
    Due tasks again a minute later, 0 events added; `/workflow-steps` lists
    the five; Run now on FX rates `202` and a `manual` run; `DELETE
    /workflows/due-tasks` `409`; no warnings.
  - As built: `src/workflows/upkeep.rs` (steps, `seed`, ids `fx-rates`,
    `housekeeping`, `due-tasks`). Seeded at start in
    `start_server_with_shutdown`, not by a migration (it needs the config:
    `fx.enabled`, `fx.interval_hours`, which now only seed it), so
    suggestions stay v45; test servers seed nothing. `every` triggers, so
    each runs at start as the loops did. `fx::spawn`, `model_errors::spawn`,
    `notifier::spawn` are gone; `POST /fx-rates/refresh` stays. Steps run
    their database work in `spawn_blocking`; `notify-send` is skipped under
    test. Known effect: runs share the engine's 2 slots, so while two long
    runs go (a night's reading and an upload's), Due tasks waits for a slot.
- [x] **T10 Watchers publish.** The statements and notes watchers only
  publish `file.appeared`/`file.changed`; steps `import_statement_file` and
  `mirror_note` do the work. Their sweeps become scheduled backstops.
  A statement PDF is read on arrival inside `import_statement_file` (moved
  from T08); the upload route keeps answering with the staged outcome.
  - Boundaries: inotify handling stays in the watchers; the import and
    mirror logic moves into steps without change.
  - Done when: the watcher tests pass; a file dropped while the server is
    down is picked up after a restart.
  - Verify: on the standalone server, drop a statement into the intake and
    see the event and the run.
  - Evidence (2026-12-29): `cargo test --workspace`: maia 535 passed (new
    `workflows::files::tests::the_seeded_workflows_are_valid_and_mirror_notes_needs_a_folder`,
    `…::a_statement_dropped_while_the_server_was_down_is_imported_after_a_restart`
    (the CA fixture, published at the watcher's start, staged by one run; a
    notes signal does not start it; the backstop after 15 minutes),
    `notes_mirror::tests::an_unchanged_note_is_not_written_again`; the live
    `notes_mirror::watch` test now goes through the engine and fails, "a pass
    started another", without the fix below), maia-read 77, maia-ui 23, ai 26.
    `grep -rn "time::interval" server/src` finds nothing. Live-DB copy
    (v39 → v44): a CA file in the intake while down was published at start
    and staged ("3 statements staged"); one dropped while running gave
    `file.appeared` (intake, then dump) and runs ("3 statements already
    in": same bytes); a note edited on disk gave `file.changed`, was
    imported, and the runs settled (3 Mirror notes runs, then none); no
    warnings.
  - Found and fixed: `export_note` rewrote every note's file on every pass,
    so each pass's own writes (`CLOSE_WRITE`) started the next: 64 runs in
    a minute on the copy. The old watcher had the same loop, unrecorded. A
    file already as it should be is now left alone (only its mtime set,
    through a read-only handle).
  - As built: `src/workflows/files.rs` (steps, `seed`, ids
    `import-statements`, `mirror-notes`; triggers the watcher's kind and
    every 15 minutes, condition `fieldEquals data.folder`), seeded at start
    with the upkeep ones through `workflows::seed` (Mirror notes on only with
    `notes_dir`), so suggestions stay v45. The statements watcher publishes
    one `file.appeared` per distinct path per inotify batch (`None`, an
    overflow, as one without a path) and, at start, one per file waiting in
    the dump tree or taken by the intake; without inotify it publishes
    nothing and the 15-minute run scans. The notes watcher publishes one
    `file.changed` per 400 ms burst; the startup `reconcile` stays direct in
    `start_server_with_shutdown`, before the listener. `import_statement_file`
    reports a file that fails (already parked in `failed/`) in its summary
    instead of failing the run; `mirror_note` says `changed: false` (reconcile
    does not report). `POST /statements/scan` and `/statements/retry` stay.
    Not covered: imports a step makes do not carry its run id (`.run`), so a
    run's "Changes it made" lists none. Event-handling runs that change
    nothing are not pruned (`prune_runs` keeps runs with events): a few a
    day from notes edits and phone pushes.
- [x] **T11 Document pipeline on the log.** `document-pipeline.md` T04
  records its stage events in `events` (class `signal`, kind
  `stage.<name>`) instead of its own `pipeline_events` table.
  - Boundaries: that plan file only; its T04 is built under that plan.
  - Done when: `document-pipeline.md` no longer defines `pipeline_events`
    and points at this plan's `events`.
  - Verify: `grep -n pipeline_events server/context/plans/document-pipeline.md`
    is empty.
  - Evidence (2026-12-29): the grep is empty (and finds `pipeline_events`
    nowhere else in `server/context` but this plan). `document-pipeline.md`'s
    Design says stage events are `stage.<name>` signals about the document
    (as `receipt.read`/`statement.read`), with the workflow run as `run_id`
    and the reading's run in `data.readRun`; its T04 also extends
    `events::prune` to keep each document's latest `stage.*` event per kind,
    the exception its own table had.

### Phase 3: what receipt lines carry

- [x] **T12 Package size on lines.** The v2 item gets `package` (amount and
  unit as printed: "160G", "1 kg", "1L", "6x0,33L"), apart from the
  `quantity`/`unit` sold. The prompt asks for it, and `receipt_normalize`
  also pulls a size out of the printed name with one parser
  (`matching/text.rs`). "1 kg" with quantity 1, unit kg and unit price =
  price becomes a 1 kg package, not a weighed kilo. A sighting records the
  package; a product without a package size gets one from its sightings when
  they agree (a `receipt` fact, published as an event). Backfill: the parser
  over existing sightings, without asking a model.
  - Boundaries: the reading schema stays v2 (a new optional field);
    `receipt_normalize`, `text.rs`, sightings, the prompt. No model call in
    the backfill.
  - Decided (2026-12-29): T12 takes v45 (suggestions v46). A package is an
    amount and a unit, `g` or `ml` (kg and l converted); a multipack is its
    total with the count kept ("6x0,33L" = 1980 ml, 6). `products.package_grams`
    (no product has one) becomes `package_amount` + `package_unit` (+
    `package_count`), so T18 can price per 100 g or per litre.
  - Done when: normaliser tests on the live examples (DORITOS PAPRIKA 160G,
    CARSKA MJE.S-BUDGET 1 kg, LOOK LIMONADE ZERO 1 (cut off, no size),
    6x0,33L, PRSA PILEĆA K PLU 0.709 kg weighed); backfill tests.
  - Verify: on the live-DB copy, record products with a package size before
    (0) and after the backfill.
  - As built: `matching/text.rs` (`Package`: `find` in a printed name,
    `parse` a whole size, `Display` "160 g" / "1.5 l" / "6 x 330 ml";
    `line_package`); `ParsedItem.package` (schema, prompt rule 10);
    `receipt_normalize::package`; v45 `db::package_sizes`;
    `catalog::{fill_package, package_of, PACKAGE}`, `sight` records the
    line's package; `PUT /products/:id` takes `package` as text (`422`
    otherwise); `ProductRow` gives `package` plus its parts. Grams paths
    (`alias`, `learn`, pricing a product's sightings) read only a `g`
    package; `learn` without grams leaves the package. Desktop: product page
    shows and edits the package as text.
  - Known: "6 *650G HACHE 20%" (a six-pack of patties, 650 g in all) reads
    as 6 × 650 g; a printing that puts the count before a total is not told
    apart.
  - Evidence (2026-12-29): `cargo test --workspace`: maia 540 passed (new:
    `a_lines_package_comes_from_what_is_printed` on the five live examples,
    `migration_v45_gives_sightings_and_products_their_package`, the
    package cases of `a_value_says_where_it_came_from_and_a_bad_one_is_refused`,
    three `text` tests), `maia-read` 77, `maia-ui` 23, `ai` 26,
    `gemini_schema_tests` 1; desktop `pnpm test` 419, `tsc` clean. Live-DB
    copy (v39 → v45): products with a package 0 → 77 (each with a `receipt`
    fact and event); sightings with one 166 of 1,536 (74 g, 92 ml, 49
    multipacks); no product's sightings disagree.

### Phase 4: matching

- [x] **T13 Suggestions.** The v46 table; writing one skips it when the same
  one is open or rejected, and marks open ones stale when their target is
  gone or already matched. `GET /suggestions?kind=&state=&origin=&page=`,
  `POST /suggestions/:id/accept|reject`, `POST /suggestions/decide {accept,
  reject}`. Accepting calls the existing function (`catalog::link`,
  `catalog::set_fields`, `receipt_links::link_in`) with source `ai` or
  `auto`; its events carry the suggestion id. Accepting a stale one answers
  `409`.
  - Boundaries: no new way to change a product or link; only the existing
    functions.
  - Done when: handler tests cover accept for each kind (effects and pricing
    as the manual route makes them), reject, bulk, stale, and a rejected one
    not written again.
  - Verify: `cargo test suggestions`.
  - As built: `src/suggestions.rs` (`suggest`, `sweep`, `list`, `accept`,
    `reject`), `src/handlers/suggestions.rs`, v46 `V46_SUGGESTIONS`; see
    `receipts/suggestions.md`. Kinds: `product.ingredient`,
    `product.{name,brand,barcode,category,package}`, `receipt.transaction`
    ("new ingredient" is left to T15/T17). Source `ai` for origin `model`,
    `auto` for `rule`, `likeness` and `openfoodfacts`. A refused value is
    `400` and stays open; anything not open is `409`.
  - Evidence (2026-12-30): `cargo test suggestions`: 6 passed (accept per
    kind with pricing, facts, effects and event ids; reject and not again;
    stale on accept and in the list; a refused value; bulk; list filters and
    paging). `cargo test --workspace`: maia 546, `maia-read` 77, `maia-ui`
    23, `ai` 26. Live-DB copy migrates to v46.
- [x] **T14 Free matching steps.** `match_rules` (`matching::run_all`);
  `match_other_stores` (same barcode on a linked product → apply, a sure
  rule, with its category; same brand + normalised name → suggest; two
  different ingredients → nothing); `match_likeness` (the receipt page's
  `overlap` scoring from `matching::products::lines`, taken out into one
  function both use, best one at or above `LIKELY_INGREDIENT` (0.5));
  `payments_missed` (a receipt without a transaction, not cash: the nearest
  live expense not held by another receipt and which hard test it failed;
  suggested only when one is clearly nearest, otherwise the reason alone,
  e.g. "nothing within ±30 days").
  - Boundaries: the hard tests in `matching/transactions.rs` are unchanged;
    the receipt page's likely ingredient gives the same answers.
  - Done when: unit tests cover barcode apply, brand+name suggest,
    conflicting evidence, below-threshold likeness, a single shared word
    ("filet") giving nothing, off-by-amount, late posting, foreign currency,
    held by another receipt, and two equal misses.
  - Verify: `cargo test matching::`; `pnpm test` for the likely ingredient.
  - As built: `src/matching/sweep.rs` (`other_stores`, `likeness`,
    `payments`), `transactions::missed`, steps in `src/workflows/matching.rs`;
    `products::{ingredient_score, likely, live_ingredients,
    LIKELY_INGREDIENT}` shared with `lines`, whose `LineView.likely` the
    receipt page now shows (`likelyIngredient`, `lib/lineProducts.ts`).
    See `receipts/suggestions.md`.
  - Decided while building, from the live-DB copy: the step is stricter than
    the page: one shared word of a longer printing is not suggested
    ("Pileći filet" → Norwegian Salmon Filet, "Radler XXL" → Mozzarella
    Grated Xxl), nor a tie. A missed payment fails exactly one test (exact
    amount late at the shop; right days, ≤ 10 % off; another currency,
    right days, ≤ 3 %): allowing both off made small receipts find a
    library or Amazon 20–30 days away.
  - Evidence (2026-12-30): `cargo test matching::`: 64 passed (6 new in
    `sweep::tests`: barcode apply with category, brand+name suggest,
    conflicting barcode and brand+name, likeness threshold, "filet", ties,
    one word, off-by-amount, late posting, foreign currency, cash, held by
    another receipt, two equal misses, both off, late elsewhere; 1 new in
    `products` for the page's `likely`). `cargo test --workspace`: maia
    553, `maia-read` 77, `maia-ui` 23, `ai` 26; desktop `pnpm test` 421,
    `tsc` clean. Live-DB copy: other stores 0 (no product of a second store
    is linked yet), likeness 13 suggested (9 tied, 7 one word), payments 64
    receipts looked at, 1 suggested (Intermarche, 5.00 EUR less the same
    day), the rest "nothing near" or "has another receipt".
- [x] **T15 Model step.** `match_model`: per store, batches of up to N open
  products (no ingredient, category, brand or package; not ignored; no open
  suggestion with the same fingerprint) with the ingredient list, through
  the `receipt_matching` route and within the daily cloud limits
  (`Model::affordable`). It suggests a category, clean name, brand, package
  size, and an existing ingredient or "new: X" (food and drink only).
  Unknown ids are dropped (as in `assist.rs`); what it left out is counted.
  - Boundaries: suggestions only; the `ai` crate unchanged.
  - Done when: stub-model tests cover a valid answer, an unknown id, running
    over budget, a restart, and a fingerprint that stops a second ask.
  - Verify: `cargo test match_model`.
  - As built: `src/matching/model_match.rs` (`waiting`, `next_batch`,
    `prompt`, `schema`, `record`), the step `MatchModel` in
    `src/workflows/matching.rs`, kind `product.new_ingredient` in
    `suggestions.rs` (accepting it is `400` until T17's form). "Asked" is a
    `product.asked` signal with the product's fingerprint (no table): a
    product the model gave nothing for is not asked again either.
  - Evidence (2026-12-30): `cargo test match_model`: 3 passed (a valid
    answer, an unknown ingredient id, a made-up product, a non-food
    ingredient and a bad package dropped and counted; nothing applied;
    asked once and again after a change; a run stopped by its call limit
    carried on by the next; out of budget asks nothing). `cargo test
    --workspace`: maia 556, `maia-read` 77, `maia-ui` 23, `ai` 26.
- [x] **T16 Open Food Facts by name.** `lookup_openfoodfacts`: search by
  name and brand, rate-limited, cached by query, only when there is a brand
  or a model-cleaned name. It suggests a barcode, brand and package size,
  and adds a nutrition draft to a "new ingredient" suggestion. A setting
  turns it off.
  - Boundaries: `openfoodfacts.rs`; no network in tests (recorded
    responses).
  - Done when: parser tests on recorded responses; more than one close hit
    gives no suggestion; turned off, it calls nothing.
  - Verify: `cargo test openfoodfacts`.
  - As built: search half of `src/openfoodfacts.rs` (`hits`, `query`,
    `close`, `cached`/`keep`, `search`, the setting), `src/matching/
    off_lookup.rs` (`wanted`, `record`), step `LookupOpenFoodFacts`;
    cache table `openfoodfacts_searches` (v47, not in the original list);
    `GET`/`PUT /suggestions/settings {openFoodFacts}`; config
    `openfoodfacts_url`/`openfoodfacts_spacing` (not in the config file).
    A draft goes in the new-ingredient suggestion's `value_json`;
    `suggest` compares values without it.
  - Evidence (2026-12-30): `cargo test openfoodfacts`: 7 passed (a
    recorded answer for "ferrero nutella" read; nine close hits give
    nothing, "Nutella Plant Based" exactly one: barcode and package
    suggested, nutrition drafted; no brand or clean name, not searched;
    cached answers searched again by nothing; turned off, no call).
    `cargo test --workspace`: maia 561, `maia-read` 77, `maia-ui` 23, `ai`
    26. Live-DB copy migrates to v47; the step was not run against the
    real service with real product names.
- [x] **T17 Matching workflows and the Suggestions page.** The three seeded
  matching workflows. Desktop: a paged Suggestions page (System group;
  filter by kind and origin; reason, confidence and model on each row;
  Accept / Reject; ticks for bulk). "New ingredient" opens the filled
  ingredient form, and saving it links the product. A count on the Products
  page and in the Overview's waiting counts. Each run's summary has %
  products linked, % with a category, % with a package, % food and drink
  lines priced, and receipts without a transaction; the page shows
  accepted/rejected per kind, origin and model.
  - Boundaries: seeded workflows, `maia-read` counts, the desktop; nothing
    is applied that is not a sure rule.
  - Done when: `maia-read` tests for the counts; `pnpm test`; a headless
    drive shows accept, reject, bulk and the new-ingredient form.
  - Verify: on the live-DB copy, run "Nightly matching" with stub models and
    record the suggestions per step.
  - Decided (2026-12-30): all three seeded workflows start on (Open Food
    Facts is switched off on the Suggestions page).
  - As built: `workflows::matching::seed` and step `matching_coverage`;
    `maia_read::suggestions` (`open`, `coverage`, `decided`), `Waiting.
    suggestions`; accept takes `{ingredientId}` for a new ingredient;
    desktop `views/suggestions.ts`, `lib/suggestions.ts`, the ingredient
    form filled from a suggestion (`newIngredientFor` in
    `views/ingredient.ts`), counts on the Overview, sidebar and Products.
  - Evidence (2026-12-30): `cargo test -p maia-read suggestions` 2 passed;
    server `the_matching_workflows_are_seeded_valid_and_run_on_a_reading`,
    `a_new_ingredient_is_accepted_with_the_one_the_form_made`; workspace:
    maia 563, `maia-read` 79, `maia-ui` 23, `ai` 26. `pnpm test` 427,
    `tsc` clean. Headless drive (stubbed invoke): accept, reject, ticked
    bulk accept (the new ingredient refused, the other accepted), the Open
    Food Facts switch, Make… → the form filled from the draft → create →
    accept with `{ingredientId}`; Products shows the count.
  - Live-DB copy, "Nightly matching" with a stub model answering nothing,
    Open Food Facts off (0.8 s): rules 250 receipts, 0 changed; other
    stores 0; likeness 13 suggested (9 tied, 7 one-word skipped); missed
    payments 1 of 64; model 140 products asked in 10 calls (store
    batches), 331 left; coverage 0% food products linked, 71% with a
    category, 16% with a package, 64 receipts without a transaction.

### Phase 5: prices

- [x] **T18 Products on the price pages.** `maia-read`: prices of products
  without an ingredient from their sightings (per 100 g or per litre when
  weighed or with a package size, otherwise per item, flagged as not
  comparable). Desktop: the Ingredients list's "Products without an
  ingredient" filter with the latest price, 12-month trend and cheapest
  store, each row opening the product with Choose ingredient. Price
  comparison shows how many there are, linked to that filter.
  - Boundaries: reads in `maia-read`; `views/ingredients.ts`,
    `views/priceComparison.ts`.
  - Done when: `maia-read` tests for per-100 g, per-litre and per-item;
    `pnpm test`; a headless drive shows the filter and the count.
  - Verify: on the live-DB copy, record how many products get a price on
    the page.
  - As built: `maia_read::product_prices` (`without_ingredient`, `Basis`
    per100g / perLitre / perItem; a line's own package first, then weighed
    (g or ml from 10 up), then the product's package, else per item); desktop
    command `list_product_prices`; Ingredients' Show filter ("Ingredients" /
    "Products without an ingredient", `showProducts()`), rows open
    `#/products/<id>` through the list page's new `address`, its noun follows
    the filter; `lib/productPrices.ts` (latest, comparable lines, cheapest,
    trend); Prices' note "N products have prices but no ingredient … See
    them". The Latest column puts its unit in each cell.
  - Found: the reading put the count in the size's unit on 20 lines ("1 g"
    of a 345 g sauce, 319 EUR / 100 g); a line's package now goes first and a
    g or ml weight under 10 is a count. 4 lines whose size follows a dot have
    no package (see `receipts/products.md` known gaps).
  - Evidence (2026-12-30): `cargo test -p maia-read product_prices` 5 passed
    (per 100 g, per litre, per item, a count read as grams, what counts);
    workspace maia 563, maia-read 84, maia-ui 23, ai 26; desktop `pnpm test`
    431 (`productPrices.test.ts` 4 new), `tsc` clean, `cargo build -p
    maia-ui`. Headless drive: Prices reads "3 products have prices but no
    ingredient … See them"; the link sets Show to products, count "3 products
    without an ingredient", rows with "1.00 EUR / 100 g", "2.00 EUR / l",
    "1.40 EUR / item" (marked Per item), trends, cheapest; a row's link is
    `#/products/p3`; switching back lists the ingredient; no errors. Live-DB
    copy: 440 of 449 open food products get a price (1,469 lines): latest
    per 100 g 71, per litre 32, per item 337.

- [ ] **T19 Validation and cleanup.** Server, `ai`, `maia-read` and desktop
  tests pass; `maia-ui` builds; clippy run (or its swagger-ui failure
  reported). On a copy of the live DB: run every seeded workflow once and
  record here, before and after, products with an ingredient, a category and
  a package size, lines priced, receipts without a transaction, and
  suggestions per step. Then update `overview.md`, `receipts/reading.md`
  (scheduled reading → workflows), `receipts/matching.md`,
  `receipts/products.md` (known gaps), `desktop/ui.md`, the glossary (Event,
  Workflow, Step, Suggestion), `context-map.md`, and `decisions/` (the event
  log and workflows). Delete this plan.
  - Boundaries: no new behaviour.
  - Done when: every check above passes with evidence recorded, and context
    and code agree.
  - Verify: `git grep -n "scheduled_runs\|pipeline_events" server/context`
    finds nothing that describes them as current; this file is gone.
