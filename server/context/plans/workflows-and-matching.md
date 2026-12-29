# Workflows, events and matching

**Status:** not started (planned 2026-12-29). Absorbs `matching-sweep.md`.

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
  R --> S[steps: read, match, sweep, fx, prune, notify, import...]
  S --> W
  E --> H[History: per item + global]
  S --> G[(suggestions)] --> U[desktop: accept / reject] --> W
```

Tables (from v40; v39 is the current schema):
- `events (seq INTEGER PRIMARY KEY, id, at, kind, class change|signal,
  subject_table, subject_id, actor_kind, actor, run_id, suggestion_id,
  before_json, after_json, data_json, undone_at)`, indexed by
  `(subject_table, subject_id, seq)` and `(kind, seq)`.
- `workflows (id, name, enabled, triggers_json, conditions_json, steps_json,
  settings_json, created_at, updated_at)`.
- `workflow_runs (id, workflow_id, trigger, event_from, event_to, started_at,
  ended_at, state running|done|failed|cancelled, tries, summary_json,
  error)`. It replaces `scheduled_runs`, whose rows are copied over.
- `workflow_cursors (workflow_id, last_seq)`.
- `suggestions (id, kind, target_table, target_id, value_json, confidence,
  reason, origin rule|likeness|model|openfoodfacts, model, fingerprint,
  state open|accepted|rejected|stale, run_id, created_at, decided_at)`,
  with one open suggestion per (kind, target, value).

## Tasks

Phase 1: events and history

- **T01 Event log.** `src/events/`: the v40 table, `publish(tx, Event)`,
  `since(seq, kinds)`, retention (`change` kept; `signal` pruned after N
  days once every cursor has passed it), and a `tokio::sync::Notify` that
  wakes the engine.
  - Boundaries: `db.rs` migration, `src/events/`. No writer changed yet.
  - Done when: `db::tests::migration_v40_adds_events` passes on a fresh DB
    and on a copy of the live DB; unit tests cover publish inside a rolled
    back transaction (no event), ordering, and pruning that keeps uncursored
    signals.
- **T02 Writers publish.** Change events from: receipt effects
  (`matching/effects.rs`), product facts, product links/unlinks/merges
  (`matching/catalog.rs`), receipt↔transaction links (`receipt_links.rs`),
  reading state moves (`reads::apply`), statement imports, transactions
  added, ingredients created or changed, and manual edits through the API
  (actor `user`). The model name goes in `actor` wherever a model decided.
  Backfill: one change event per existing `receipt_effects` row and per
  `product_facts` row, with their original times.
  - Boundaries: only an extra `publish` in each writer. Behaviour unchanged.
  - Done when: all server tests pass unchanged, a test per writer finds its
    event in the same transaction, and the backfill count equals effects +
    facts on a copy of the live DB.
- **T03 History API and desktop.** `GET /history?subject=&kind=&actor=&from=&to=&page=`
  and `GET /history/:table/:id` (`maia-read`). Desktop: a History section on
  the receipt, product, ingredient, store and transaction pages, and a
  paged global History page (System group) filtered by kind, actor, model
  and date. Undo is offered where today's routes allow it.
  - Done when: `maia-read` tests for the queries, `pnpm test` passes, and a
    headless drive (stubbed invoke) shows the per-item section and the
    global page with filters.

Phase 2: workflows

- **T04 Engine and step registry.** `src/workflows/`: the `Step` trait
  (name, settings schema, `run(ctx, input) -> Outcome {changed, summary}`),
  one registry, the v41 tables, and the engine loop. It wakes on `Notify`
  and on a 30 s tick, works out which triggers fired (schedule, event kinds
  past the cursor, a workflow finishing), checks conditions, starts runs
  within the concurrency limits, advances the cursor only after a run
  commits, and retries a failed run with backoff up to N tries. A run in
  progress when the server restarts is marked failed and retried.
  - Boundaries: no existing loop moved yet. Test steps only.
  - Done when: unit tests cover each trigger kind, conditions, at-least-once
    delivery across a simulated restart, retries, the concurrency limits,
    and a chain A → B that runs B only when A changed something.
- **T05 Workflows API.** `GET/POST /workflows`, `GET/PUT/DELETE
  /workflows/:id`, `POST /workflows/:id/run`, `GET /workflows/:id/runs`,
  `GET /workflow-steps` (the registry with settings schemas). Settings are
  checked against the step's schema.
  - Done when: handler tests cover create, edit, an invalid setting, Run now
    (`202`, `409` while running), and the runs list.
- **T06 Workflows desktop.** System › Workflows: a paged list (name,
  triggers, last run, state, enabled); a workflow page with triggers,
  conditions and steps (each step's settings form built from its schema),
  Run now, and its runs (paged; each run's summary and the events it
  handled). Follows `desktop/ui.md`.
  - Done when: `pnpm test` passes, and a headless drive (stubbed invoke)
    shows creating a workflow from steps, editing a trigger, Run now and a
    run's summary.
- **T07 Scheduled reading as a workflow.** Steps `read_receipts` and
  `read_statements` (today's `scheduled_reading::receipts/statements`, once
  per strategy, `scheduled_attempts` kept). The seeded workflow "Read what
  is left" uses the current window and strategies. `scheduled_runs` rows are
  copied into `workflow_runs`. The AI › Scheduled reading page moves to the
  workflow page, and the Overview line reads the workflow's last run.
  - Done when: the existing scheduled-reading tests pass through the
    workflow, and the migration copies runs on a copy of the live DB.
- **T08 Reading on arrival as a workflow.** An upload publishes
  `receipt.uploaded`. The seeded workflow "Read new receipts" (event trigger
  → `read_receipt` with the strategy that reads new documents) replaces the
  spawn in `handlers/receipt_ocr.rs`. Same for statement PDFs. Read ▾ and
  restart resume stay direct calls, but record their runs.
  - Done when: upload-to-read tests pass, a restart mid-read still carries
    on from its step, and the upload answers as fast as before.
- **T09 Housekeeping as workflows.** Steps `fetch_fx_rates`,
  `prune_model_errors`, `prune_events`, `notify_due_tasks`. Seeded workflows
  keep today's intervals. The old loops are removed.
  - Done when: each step's existing tests pass through it, and nothing in
    `src/` calls `tokio::time::interval` for these any more.
- **T10 Watchers publish.** The statements and notes watchers only publish
  `file.appeared` / `file.changed`. Steps `import_statement_file` and
  `mirror_note` do the work. Seeded workflows react to them, with the
  watchers' sweep kept as a scheduled backstop.
  - Done when: the watcher tests pass, and a file dropped while the server
    is down is picked up after a restart.
- **T11 Document pipeline on the log.** `document-pipeline.md` T04 records
  its stage events in `events` (class `signal`, kind `stage.<name>`) instead
  of a `pipeline_events` table. That plan is edited to say so.
  - Boundaries: the plan file only. Its T04 is built under that plan.
  - Done when: `document-pipeline.md` no longer defines `pipeline_events`.

Phase 3: what receipt lines carry

- **T12 Package size on lines.** The v2 item gets `package` (amount and
  unit as printed: "160G", "1 kg", "1L", "6x0,33L"), apart from the
  `quantity`/`unit` sold. The prompt asks for it, and `receipt_normalize`
  also pulls a size out of the printed name with one parser (`text.rs`).
  "1 kg" with quantity 1, unit kg and unit price = price becomes a 1 kg
  package, not a weighed kilo. A sighting records the package, and a
  product without a package size gets one from its sightings when they
  agree (a `receipt` fact). Backfill: the parser over existing sightings,
  without asking a model.
  - Done when: normaliser tests on the live examples (160G, 1 kg, LOOK
    LIMONADE ZERO 1, 6x0,33L, PRSA … 0.709 kg weighed); on a copy of the
    live DB, the backfill's count of package sizes found is recorded here.

Phase 4: matching

- **T13 Suggestions.** The v42 table, writing one (skipping it when the same
  one is already open or rejected, marking it stale when its target is gone
  or already matched), and `GET /suggestions`, `POST
  /suggestions/:id/accept|reject`, `POST /suggestions/decide {accept,
  reject}`. Accepting goes through the existing function (`catalog::link`,
  `catalog::set_fields`, `receipt_links::link_in`) with source `ai` or
  `auto`, and publishes events that carry the suggestion id. A stale one
  answers `409`.
  - Done when: handler tests cover accept for each kind (with effects and
    pricing as the manual route makes them), reject, bulk, and stale.
- **T14 Free matching steps.** `match_rules` (`matching::run_all`);
  `match_other_stores` (same barcode on a linked product → apply, a sure
  rule; same brand + normalised name → suggest; two ingredients → nothing);
  `match_likeness` (the receipt page's `overlap` scoring, taken out into one
  function, best one at or above `LIKELY_INGREDIENT`); `payments_missed`
  (for a receipt without a transaction that is not cash: the nearest
  expense and which hard test it failed, suggested only when one is clearly
  nearest). The hard tests in `matching/transactions.rs` stay unchanged.
  - Done when: unit tests cover barcode apply, brand+name suggest,
    conflicting evidence, below-threshold likeness, a single shared word
    ("filet") giving nothing, off-by-amount, late posting, foreign currency,
    and two equal misses.
- **T15 Model step.** `match_model`: per store, batches of open products
  (no ingredient, category, brand or package; not ignored; no open
  suggestion with the same fingerprint) with the ingredient list, through
  the `receipt_matching` route, within the daily cloud limits. It suggests
  category, clean name, brand, package size, and an existing ingredient or
  "new: X" (food and drink only). Unknown ids are dropped. It counts what
  it left out.
  - Done when: stub-model tests cover a valid answer, an unknown id, running
    over budget, a restart, and a fingerprint that stops a second ask.
- **T16 Open Food Facts by name.** `lookup_openfoodfacts`: search by name
  and brand, rate-limited, cached by query, only when there is a brand or a
  model-cleaned name. It suggests barcode, brand and package size, and adds
  a nutrition draft to a "new ingredient" suggestion. It can be turned off.
  - Done when: parser tests on recorded responses; more than one close hit
    gives no suggestion; no network call in tests.
- **T17 Matching workflows and the Suggestions page.** Seeded workflows:
  on `receipt.read` → the free steps for that receipt; on
  `statement.imported` → `match_rules` + `payments_missed`; nightly after
  "Read what is left" → all matching steps. Desktop: a paged Suggestions
  page (filter by kind and origin; reason, confidence and model on each row;
  Accept / Reject; ticks for bulk). "New ingredient" opens the filled
  ingredient form. A count shows on the Products page and in the Overview's
  waiting counts. Each run's summary has % products linked, % with a
  category, % food and drink lines priced, and receipts without a
  transaction. The page shows accepted/rejected per kind, origin and model.
  - Done when: `pnpm test` passes; a headless drive shows accept, reject,
    bulk and the new-ingredient form; `maia-read` tests for the counts.

Phase 5: prices

- **T18 Products on the price pages.** `maia-read`: prices of products
  without an ingredient from their sightings (per 100 g or litre when
  weighed or with a package size, otherwise per item, flagged). Desktop:
  the Ingredients list's "Products without an ingredient" filter with their
  latest price, 12-month trend and cheapest store, each row opening the
  product with Choose ingredient. Price comparison shows a count of them,
  linked to that filter.
  - Done when: `maia-read` tests for per-100 g, per-litre and per-item;
    `pnpm test`; a headless drive shows the filter.

- **T19 Validation and cleanup.** Server, `ai`, `maia-read` and desktop
  tests pass; `maia-ui` builds; clippy (or its known swagger-ui failure
  reported). On a copy of the live DB (see the standalone-server memory):
  run every seeded workflow once and record here, before and after: products
  with an ingredient, a category and a package size, lines priced,
  receipts without a transaction, and suggestions per stage. Then update
  `overview.md`, `receipts/reading.md` (scheduled reading → workflows),
  `receipts/matching.md`, `receipts/products.md` (known gaps),
  `desktop/ui.md`, the glossary (Event, Workflow, Step, Suggestion),
  `context-map.md`, and `decisions/` (the event log and workflows). Delete
  this plan.
