# 0001 Event log and workflows

**Decided:** 2026-12-29. **Built:** v40–v47, 2026-12-29/30. Current state:
[workflows.md](../workflows.md), [receipts/suggestions.md](../receipts/suggestions.md).

## Context

Background work was six loops, each with its own timer and idea of a run
(scheduled reading, FX rates, model-error pruning, the due-task notifier, the
statements and notes watchers), plus a fire-and-forget spawn for reading on
arrival. History was split between `receipt_effects` and `product_facts`,
neither saying which model or run made a change. Nothing matched products to
ingredients or categories by itself.

## Decisions

1. **One event log, persisted.** `events` is append-only in SQLite; a change
   and its event share a database transaction. Each workflow keeps a cursor,
   so nothing is missed across restarts; delivery is at least once and steps
   are idempotent.
2. **The history is the same log.** Change events carry the actor (rule,
   model, user, system), the model or rule, the run, the suggestion and
   before/after, and are kept forever. Signal events are pruned after a set
   time (30 days), only once every cursor has passed them.
3. **State stays in its tables.** Events explain changes and trigger work; no
   event sourcing. Undo goes through the existing routes.
4. **Steps in code, combined in the desktop.** A capability is one Rust step
   with a settings schema; a workflow combines triggers, conditions and steps.
5. **Triggers:** a daily window or every N minutes, event kinds, another
   workflow finishing (optionally only when it changed something), Run now.
   A watched folder publishes `file.appeared`; it is no trigger of its own.
6. **Every loop moved onto it.** No timer loop of its own is left in the
   server; the folder watchers only publish events.
7. **Matching suggests, except sure rules.** Learned names, the strict
   transaction link and the same barcode on a linked product at another store
   apply by themselves; everything else (brand and name, likeness, models,
   Open Food Facts) is a suggestion to accept or reject. A rejection is
   remembered and never suggested again.
8. **Fixed conditions, no expression language;** one run per workflow, at
   most 2 at once.
9. **Price pages include products without an ingredient,** per 100 g, per
   litre or per item (not comparable).

## Consequences

- Adding background work means writing a step and seeding or composing a
  workflow; History and What happened show it without more code.
- Auto-applying more suggestion kinds is open: the Suggestions page counts
  accepted and rejected per kind and origin, to decide on evidence.
- The 2-at-once limit can delay Due tasks behind two long runs.
