# Context Map

## Overview
This file indexes all durable context artifacts for the Maia project.

Every plan carries a `**Status:**` line under its title; that line, not the checkboxes, says
whether the work shipped.

## Core Context Files
| File | Purpose |
|---|---|
| `overview.md` | Project overview, architecture, key decisions |
| `glossary.md` | Domain-specific terms and definitions |
| `context-map.md` | This file — index of all context |

## Domain Context Files
| File | Purpose |
|---|---|
| `nix/packaging.md` | How the flake packages (`maia`, `frontend`, `maia-desktop`) are built: per-package scoping (`-p maia`), crane deps caching, pnpm frontend, crane-tauri app, utoipa-swagger-ui download vendoring, build-environment gotchas |
| `desktop/ui.md` | The desktop app: shell and routing, the standard every page follows (list, item page, in place, form, paging, ordering, states), the parts in `src/ui/`, palettes and appearance (XDG, portal), what each page shows and where its code is, the window and package, how to check a change headlessly, what is not built |
| `statements/account-tree.md` | The account tree: roots (institution, kind, source) and leaves, the `cash`/`savings`/`securities` vocabulary, how an import finds or makes a root, setting an identity without breaking the tree, the desktop's view of it, and where the code lives |
| `statements/entry-lifecycle.md` | Statement entry status model: which statuses are user decisions and which are derived, what a live statement is and what it claims, the staging/re-read branches, retrying a failed entry, the review's empty state, what a parser records, where a file sits (`staged`/`parsed`/`discarded`), and the known gaps |
| `statements/pdf-readings.md` | Firstrade PDF statements: text, header and kept pages read by code (pending settlement cut), the strategy that reads it, the cash check, every model call in `statement_readings` with its JSON, the saved reading, choosing or merging a reading and staging it again, the desktop's Readings view, the known gaps |
| `statements/trades.md` | Trades and positions: what each parser keeps (signed cash + side/symbol/quantity/price, identity unchanged), staging and re-reading a trade read without details, booking a trade as one transfer cash leaf ↔ securities leaf with a server-only `trades` row, average-cost positions and realised gain, opening positions, and where the code lives |
| `reading-state-machine.md` | The one state machine receipts and statement PDFs are read through: states, events, effects, what differs per kind (passes, the better answer, current reading, applying, restart carrying on from its step), the `document_reads` row and its projections, inference for documents from before it |
| `receipts/reading.md` | Receipt reading step by step: which steps use a model, the AI configuration and its API (models, strategies, the matching routes), how a model is called (list order, cool-downs, call slots, unloading an idle local model), strategies (logics, the one that reads new documents, Read ▾, what incomplete means, which reading is current, the v35 conversion), the day's cloud budget (every call to a cloud model counts), the scheduled reading (what it reads, once per strategy, the window, Run now, runs), the desktop's AI pages, comparing and merging readings, what is saved, every attempt in `receipt_readings`, the checks, what the model is asked (date as printed) and how each answer is cleaned (`receipt_normalize`), where the picture is, the known gaps, and how a receipt reaches a statement transaction |
| `receipts/matching.md` | Receipts: never an expense; the phone only sends; the v2 reading; the rules every matcher follows (one candidate, source auto/ai/manual, effects, remembered undos); stores by tax number, learned name and brand with rename/new/same recommendations; transactions by exact amount, purchase day, card and shop; lines priced from learned names; Improve with AI; correcting a reading and what follows from it; confirming (which locks a receipt and files its picture) and deleting; the endpoints, the desktop page and where the code lives |
| `receipts/products.md` | Products: what shops sell as receipts print it, food or not, per store; sightings, keys and facts (where each value came from); how sightings are made and pruned; manual enrichment routes (edit, Open Food Facts lookup, link to an ingredient pricing every line incl. confirmed receipts, unlink, ignore, merge); what a confirmed receipt still leaves open (`stillOpen`); the desktop's Products pages; known gaps |
| `receipts/suggestions.md` | Suggestions (v46): the free matching steps (other stores, likeness, missed payments) and what each applies or suggests; the model step (batches per store, budget, asked-once fingerprints); Open Food Facts by name (close hits, cache, setting); the seeded matching workflows and coverage; what a matcher proposes, the kinds and what accepting each calls (source ai/auto, events carrying the suggestion id), when one is stale, remembered rejections, the `/suggestions` routes (list, accept, reject, decide many) |
| `energy.md` | The phone's profile (`POST /profile`, v31), BMR and TDEE worked out as the phone does (BMR × its activity factor; workout burn shown, never added), the intake and weight trends, observed TDEE, what a day of `maia_read::energy::timeline` carries, and the Overview's lanes chart |
| `waybar-agenda.md` | `GET /agenda` (overdue, due today, events, next event, the Overview's waiting counts) and the three Maia Waybar modules in `~/.dotfiles` (tasks, events, to process; click opens Maia) |

The FitFat offline-first sync contract lives in the sibling repo, not here:
`mobile/context/sync/sync-contract.md` (it mirrors `~/Projects/fitfat/docs/api/openapi.yaml`).

## Plans

`context/plans/` holds only plans being worked on or waiting to start. A finished plan is
deleted once what it built is described in the files above.

### In progress
| Plan | Status | Description |
|---|---|---|
| `mail-and-calendar-accounts` | T01, T08 and T09 of 11 done; T02 and T03 built but not tried with real accounts | Outlook and Gmail accounts owned by the server: OAuth, mail sync, reading, tagging, trashing, drafts (no sending), with a desktop Mail page. Calendar events are tasks: made on the desktop, or read in from Google and Outlook |
| `reading-strategies` | Built and tested; left: one real batch against Ollama, then delete the plan | Named steps with a logic (first usable, every step, until complete) read receipts and statement PDFs, chosen from Read ▾; one per kind reads new documents |
| `workflows-and-matching` | T01–T18 of 19 done (event log, writers publish, History, workflow engine, workflows API, workflows desktop, scheduled reading, receipt reading on arrival, upkeep and the watched folders as workflows), the document pipeline's stage events on the log, package sizes on receipt lines (v45), suggestions (v46), the matching steps and workflows, the Suggestions page, products on the price pages; next T19 (validation and cleanup) | One persisted event log (also the change history, per item and global), workflows (schedule, event and chain triggers + conditions + steps in code, composed in the desktop) replacing every background loop, package sizes on receipt lines, a matching sweep (sure rules apply, the rest are suggestions), and products on the price pages |
| `receipt-issues` | Built and tested on a copy of the live database; left: deploy server and desktop together, then delete the plan | One server-side list of what is wrong with a receipt, shown the same everywhere, and structured read failures |

### Not started
| Plan | Description |
|---|---|
| `document-pipeline` | Phase 1 (faults) built, not deployed; next: named stages for every document, an event per stage (signals in the shared event log), versioned transformations, a watchdog, and monitoring; starts with the faults an audit found |
| `knowledge-base-similarity-search` | A hand-rolled TF-IDF index over notes and captured URLs, a cosine-similarity "find related" feature, a free-text search view, and a desktop knowledge-base screen |
| `meeting-recording` | A `meetings` table, server-side microphone capture, background transcription through the existing `ai` crate, and a desktop Meetings screen |
| `remote-backup` | `GET`/`PUT /remote-backup/settings`, a staging-tree assembly, a scheduled upload task, a status endpoint and a desktop Settings section; `rclone` is not currently packaged |
| `day-to-day-recording` | Deliberately deferred idea capture for continuous lifelogging. Not an implementation plan — it has no task stack by design |

### Not to rebuild
Dropped or removed on purpose:
- A socket daemon and the `maia` CLI over it (calendar, Waybar, todo.txt, Chrome tables): the
  HTTP service replaced it.
- FTS5, embeddings or a knowledge graph for search: `knowledge-base-similarity-search` keeps
  the goal with a hand-rolled index.
- Budget tracking and auto-categorization; Monte Carlo scenarios (scenarios are deterministic).
- The desktop's Experiments page (the phone dropped experiments in schema v37) and the old
  Insights page's fixed charts, which moved to the pages they belong to. A separate Explore page
  (explorer or agent view) was proposed and dropped on 2026-12-11: see the Overview chart decision.

## Decisions
| Decision | Date | Summary |
|---|---|---|
| What is wrong with a receipt is one list, from the server | 2026-12-21 | `receipt_issues` ranks it (blocking, fault, wrong, open, info) for the list, page, filter and confirm dialog; why the last read failed is kept apart, structured (`last_failure`). Optional fields only inform; a receipt's age is no fault. `receipts/reading.md#issues` |
| Data across kinds is read on one Overview chart | 2026-12-11 | No Explore page or agent view: the Overview gets one time chart over any range, lanes on one shared time axis (eaten kcal and its trend against TDEE, macros, weight, workouts, spending), replacing its small charts, and pages keep the charts about their own items (Meals gets a range above its figures, macro charts and a calorie trend). TDEE uses the phone's values: BMR × the phone's PAL, the same figure the phone shows; workout kcal are shown, never added (the PAL covers them); an observed TDEE from intake and the weight trend sits beside it. Built: `context/desktop/ui.md`, `context/energy.md` |
| Daily limits on every cloud call, per service and per model; a nightly sweep reads what is left | 2026-12-19 | Every call to a model that is not local counts, whoever made it (arrival reads, Read ▾, Improve with AI, the scheduled reading, a model's Test), against its service's limit (the host: one account; 20 a day unless set, none allowed) and its model's own (none unless set); no total across services. Set by hand. Past one, that model is refused until local midnight (not a cool-down); other services and local models carry on. Reading on arrival is unchanged; a scheduled strategy per kind reads failed, needing review and never read documents in a daily window (or Run now), once per strategy as it is, a failing one up to N tries. Models, strategies and the schedule moved from Settings to an AI sidebar group. Since 2026-12-29 the sweep is the seeded workflow "Read what is left" (its window, strategies and tries are the workflow's). `receipts/reading.md#the-days-cloud-budget`, `#scheduled-reading` |
| Models and pipelines live in the database | 2026-12-11 | `ai_models`, `ai_routes` (fallback routes, two-step OCR → extract), `ai_field_trust`; the server writes them and applies a change without a restart (`AppState::reload_ai`). Nix only seeds models (never overwriting an edit); pipelines, field trust, reading again (`escalate`, `minMissing`) and error retention are set only from Settings. Keys stay in the secrets file. `receipts/reading.md` |
| Receipts and statements are read by strategies | 2026-12-12 | Named steps with a logic (`first`, `every`, `untilComplete`) replace the reading pipelines and escalation; one strategy per kind reads new documents, any other is chosen from Read ▾; statement PDFs too; field trust stays per receipts; a restart carries on from the step reached. Only `receipt_matching` keeps a pipeline. `receipts/reading.md#strategies` |
| Receipt readings are merged by per-field trust; model errors are kept for a set time | 2026-12-11 | Each answer is merged with every other model's latest reading: each field group (shop, date, totals, VAT, lines) from the most trusted model whose value passes its checks, saved as a `merged` reading. Failed calls, cleaning fixes and failed checks go to `model_errors`, kept 30 days by default (Settings), pruned with the failed reading attempts; answered readings are kept as history. `receipts/reading.md` |
| The server is the only writer; reads are a shared crate | 2026-11-28 | `maia-read` holds config and every database read; the desktop opens `maia.db` read-only (`SQLITE_OPEN_READ_ONLY` + `query_only`) and writes through the server's HTTP API. New desktop reads go in `maia-read` |
| Desktop pages follow one standard; the phone manages some kinds | 2026-12-09 | Every desktop page uses the shared parts in `desktop/src/ui/` (`context/desktop/ui.md`). Templates, goals, repeating tasks, meals and weigh-ins are made on the phone and only shown on the desktop. The right side of the window is kept for an agent chat |
| The phone only reads finance | 2026-11-14 | The phone pulls accounts and transactions and never pushes either. Receipts go the other way: the phone only sends them, makes no draft from one, and drops its copy once the server has parsed it |
| A trade books its cash leg | 2026-11-12 | A trade is a movement, not income or expense: one transfer between the broker's cash and securities leaves plus a server-only `trades` row. Positions, average cost and realised gain are derived from that |

## External References
- `ROADMAP.md` — High-level feature roadmap
- `README.md` — Usage guide
- `../mobile/context/sync/sync-contract.md` — the FitFat offline-first sync contract
