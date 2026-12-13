# Statement entry lifecycle

How a dropped file becomes entries, what decides each entry's verdict, and when
a verdict is recomputed. The server-side truth lives in `src/statements/store.rs`.

## The two kinds of entry status

`bank_statement_lines.status` is one of six values, and they split into two
kinds:

| Status | Kind | Set by | Survives a re-read? |
|---|---|---|---|
| `imported` | user decision | `mark_imported`, once the import books a transaction | yes |
| `skipped` | user decision | `mark_skipped`, when the user deselects the entry | yes |
| `pending` | derived | staging, or a re-read | no — recomputed |
| `informational` | derived | a trade with nothing to book: staged before trades kept their details, or it moved no cash (`StatementLineDraft::is_informational`). A trade with its details is `pending` like any entry — see [trades.md](trades.md) | no — recomputed |
| `duplicate` | derived | another **live** statement holds the same `dedupe_key` | no — recomputed |
| `error` | derived | the import could not book the line (`mark_error`) — retryable | no — recomputed |

`imported` and `skipped` are the only statuses a re-read preserves. Every other
status is a function of the file's bytes plus the state of the other
statements, so it is thrown away and recomputed rather than trusted.

## What claims content

A line's cross-statement identity is `dedupe_key`. Two lines with the same key
are the same money, so at most one of them may be imported.

**Only a live statement claims its lines.** "Live" means both of:

- `deleted_at IS NULL` — the statement was not discarded
- `status <> 'ignored'` — the user said "not this file" without deleting it

The claim lookup, in `save_statement`:

```sql
SELECT l.id FROM bank_statement_lines l
JOIN bank_statements s ON s.id = l.statement_id
WHERE l.dedupe_key=?1 AND l.statement_id<>?2 AND l.status<>'duplicate'
  AND s.deleted_at IS NULL AND s.status <> 'ignored'
ORDER BY l.created_at LIMIT 1
```

A line that finds a claim stages as `duplicate` and names the line it was kept
from in `duplicate_of`: it is visible in the review but never importable. A
line that finds no claim stages as `pending`.

This is the only duplicate lookup in the codebase. `describe_duplicates` in
`src/statements/preview.rs` reads already-stored `duplicate_of` links and
performs no lookup of its own.

**Migration v12** repairs the rows that predate this rule: an entry marked
`duplicate` whose claimer has since been discarded (or ignored) goes back to
`pending`, with the claim cleared, and the statement that held it is
refreshed — a badge that says "imported" would hide it from the review's
"awaiting" filter.

## Staging and re-reading

`save_statement` has three branches, keyed on `(source, source_key)` and the
file's bytes:

| Branch | When | Effect |
|---|---|---|
| no-op | same `source_key`, same `source_hash`, statement not deleted, it still holds a `pending`/`imported`/`skipped` entry, and no trade read without its details | reports `skipped_reason = "already ingested"`; nothing is re-read |
| re-read | same `source_key` with different bytes, or the statement was deleted, or it holds no entry the user can act on, or it holds a trade read without its details (the bytes are the only place they are) | header updated, every **derived** line deleted, the fresh lines inserted and their verdicts recomputed |
| new | no such statement | statement inserted, lines staged |

The re-read branch deletes `pending`, `informational`, `duplicate` and `error`
lines and keeps `imported` and `skipped`. The delete must happen *before* the
insert: `bank_statement_lines` is unique on `(statement_id, fingerprint)`, so a
surviving line would make the re-insert a no-op and keep its stale verdict
forever.

### Where the bytes live in the key

The file sources put the file's hash in the `source_key` —
`credit_agricole:<account>:<hash>`, `firstrade:<account>:<hash>`,
`trading212:csv:<account>:<hash>`. So for a file, the same `source_key` means
the same bytes, and re-dropping a file always takes the no-op or the re-read
branch — never the "new statement" branch.

The T212 **feed** is the exception: its key is the month bucket
(`trading212:<account>:<month>`) and its hash covers the whole payload, so
every month of one fetch shares that hash. A feed sync whose payload changed
therefore re-reads every month, and one whose payload did not changes nothing.

### When a statement is read again

The no-op is a statement-level decision, so it is all-or-nothing: a statement
that holds one `pending` entry is a no-op as a whole, and its `duplicate`
entries are not recomputed. Only a statement with nothing the user can act on
is read again.

```mermaid
flowchart TD
    A[File dropped] --> B{source_key known?}
    B -- same bytes, statement live --> C{Still an entry to act on?}
    C -- pending, imported or skipped --> D[No-op: "already ingested"]
    C -- nothing --> E[Re-read]
    B -- same bytes, statement deleted --> E
    B -- different bytes --> E
    B -- never seen --> F[New statement]
    E --> G[Delete derived lines: pending, informational, duplicate, error]
    G --> H[Keep imported and skipped]
    H --> I[Insert the fresh lines]
    F --> I
    I --> J{Another live statement holds the dedupe_key?}
    J -- yes --> K[Status duplicate, duplicate_of set]
    J -- no --> L[Status pending]
```

## Transfer matches

`transfer_matches` points at the lines it pairs with `ON DELETE CASCADE`, so
deleting a derived line removes the match that used it. `match_pending` runs
right after a staging batch (`src/statements/mod.rs`), so matches are rebuilt
from the fresh lines rather than restored.

## Retrying a failed entry

An `error` entry is one the import could not book, and it is the one the user
wants to try again. A missing FX rate used to be the usual reason. Since
`src/fx.rs` backfills every currency in use, it now only happens before the
first pull (or for a currency the ECB does not publish); `POST
/fx-rates/refresh` pulls immediately, and the failed entries are then retried
here. The puller never imports anything itself. The review
offers it a checkbox like a pending entry, so it is **importable**: `pending`
or `error`.

The server already accepted one: `import_statement` short-circuits only
`imported`, `informational` and `duplicate`, so an `error` line falls through
and is booked, and `mark_imported` clears the error with it.

A failed **transfer pair** is one thing that failed, and both sides land in
`error` together. The rule that decides whether a counterpart can still be
paired accepts `error` as well as `pending` (`is_pairable` in `store.rs`), so
a retry books the transfer as one row again. An `imported` or `skipped`
counterpart still cannot be paired: the money is already booked, and pairing
it again would duplicate the transaction.

`GET /statements` reports `errorCount` alongside `pendingCount` and
`importedCount`, so a failure is visible before the file is opened. Its
`reading` lists the statement files still in `dump/` (`path`, `name`,
`source`, `since`): dropped, not yet staged, so without rows. Left out when a
`status` filter is given.

## When the review holds nothing to import

A review whose entries are all duplicates of another file has nothing to tick,
and that reads as broken unless it says why. `reviewEmptiness`
(`desktop/src/lib/statementReview.ts`) reports what can still be imported and
how many entries duplicate another file; the file's page uses it to say so,
with the way out: add the file again once the other is gone, which re-reads it
and recomputes the verdicts.

## What a parser records

A statement's `parsed_json` holds what its parser saw: the period it covers,
how many entries it made, and — for a parser that can drop rows — how many
rows it read, kept and skipped.

The Firstrade parser can drop a row: a row whose date will not parse has no
date, so it cannot become an entry. It used to be dropped by the CSV reader,
which made an export short a line with nothing to show for it. The reader now
keeps it, the parser warns about it by name, and the statement records the
counts. The review shows them (`parsedRowsSummary` in
`desktop/src/lib/statementReview.ts`): "67 rows read · 66 kept · 1 skipped".

## Where a file sits
`reconcile_files` derives each file's root from the state of its statements
rather than remembering it, and moves the file to match:

| statements for that `stored_path`          | root          |
|---------------------------------------------|---------------|
| any live statement with an unsettled entry | `staged/`     |
| every live statement imported/skipped      | `parsed/`     |
| every statement soft-deleted or ignored    | `discarded/`  |

"settled" means every entry is `imported` or `skipped`. The test is the
complement (`status NOT IN ('imported','skipped')`), so it stays correct as
statuses are added. A `pending` entry is work the user has not done; an
`error` is an import that failed; a `duplicate` is an entry another statement
still claims, which the user may yet release; an `informational` entry is one
the review never offers for import. None of them is an import, so none of them
lets the file reach `parsed/`.

The placement is derived, so it moves in both directions: a file that gains an
unsettled entry walks back to `staged/` on the next pass.

## Known gaps

Open:

- **The no-op is all-or-nothing (accepted).** A statement holding one `pending`
  entry and one stale `duplicate` entry is a no-op, so the stale duplicate
  survives. Only an all-duplicate statement is read again.
- **An informational-only feed month is touched on every sync (accepted).** It
  holds no entry the user can act on, so it is read again. Nothing is lost — the
  entries come back with the same ids — but the statement's `updated_at` moves.
- **A file with an unbookable trade waits in `staged/` (accepted).** A trade
  with its details is imported like any entry, so this is only a trade that
  moved no cash, or one whose file has not been read again since trades kept
  their details.

## The desktop

- **List** (`views/statements/list.ts`, `lib/statementSteps.ts`, on the shared
  `ui/queuePage.ts`): one row per dropped file (a feed's statement stands
  alone), with its steps (added, read, accounts, imported), what is left, and a
  button for the next step. "Import" from the list books every entry the file
  offers as the parser suggested; a file with a new account or a blocked entry
  says "Check" instead. Stages: Needs you, Imported, Ignored; a source filter;
  a status filter (the last step done) and ordering by clicking the steps header.
- **File page** (`views/statements/detail.ts`, on `ui/review.ts`): every button
  on top ("Import N and next", tick, skip, ignore, delete), the four steps, and
  one table of entries grouped by account. Each account row says where its
  entries go, offers the institution and "Choose an account" (which writes the
  number on it through `PUT /accounts/:id/identity`). A transfer is one row. An
  entry the preview says cannot be booked is marked, with the reason. The raw
  JSON shows alone or beside the table; the last choice is remembered.
- What the page says the import will do is `POST /statements/preview`, asked
  again whenever the ticks or an institution change.

## Where the code lives

| Concern | File |
|---|---|
| staging, verdicts, import | `src/statements/store.rs` |
| file placement (`staged/`, `parsed/`, `discarded/`) | `src/statements/watch.rs` |
| review payload, ignore/discard endpoints | `src/handlers/statements.rs` |
| what the import will do | `src/statements/preview.rs` |
| entry shape and `LineKind` | `src/statements/draft.rs` |

See also: [overview.md](../overview.md), [context-map.md](../context-map.md),
[glossary.md](../glossary.md)
