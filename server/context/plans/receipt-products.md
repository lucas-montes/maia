# Plan: receipt-products

**Status:** completed 2026-12-11, not committed or deployed (database goes to v29). Current state is in `context/receipts/products.md`; this plan is disposable.

## Change summary

Every product line on a receipt, food or not, becomes a **product**: what a shop
sells, as it prints it. A product may later be linked to an ingredient, but does
not need one. Each value a product holds says where it came from (the receipt,
the user, Open Food Facts, an AI). Enrichment is manual for now.

A confirmed receipt no longer hides what is still open: what is missing after
confirming (no transaction, products not identified yet) stays listed and can
be filled in later without reopening the receipt.

## Current state (code truth, 2026-12-10)

- A line is only ever matched to an **ingredient** (`src/matching/products.rs`).
  `product_aliases(store_id, printed, ingredient_id, package_grams)` (v17) learns
  printed name → ingredient per store, also under `code:<code>`.
  `receipt_line_matches(receipt_id, line, …)` records which line made which
  `ingredient_prices` row.
- An unmatched product line exists only inside `receipts.parsed_json` (and
  `receipt_readings`). Nothing records it, prices it, or lists it across receipts.
- `ingredients` requires calories, protein, carbs and fat (NOT NULL) and syncs to
  the phone, so it cannot hold an unknown product.
- **Missing information is computed, never stored, and only while the receipt
  is open:**
  - `receipt_completeness::assess` (fields not read) and `receipt_checks`
    (failed checks) run on each read;
  - `openItems` (desktop `lib/receiptPage.ts`): no store, store could be renamed,
    no transaction, unmatched lines; shown in the confirm question;
  - `GET /receipt-pictures/progress` (`handlers/matching.rs`) builds `review`
    only for `confirmed_at IS NULL`.
  - After confirming, everything is locked and leaves every list, except that a
    receipt without a transaction can still get one (rules after an import, or
    by hand). Unmatched lines are forgotten; matching them needs Reopen.
- Open Food Facts lookup by barcode exists (`src/openfoodfacts.rs`,
  `handlers/lookup.rs`), used by the phone's ingredient form.
- `stores.details_source` is a single provenance string for a store's
  identifiers.
- Database at v28 (`src/db.rs` `LATEST_VERSION`; v28 is `statement_readings`, being built in parallel).

## Model

```mermaid
erDiagram
  receipts ||--o{ product_sightings : "each product line"
  products ||--o{ product_sightings : "seen as"
  products ||--o{ product_keys : "printed as / code"
  products ||--o{ product_facts : "every value, with its origin"
  products }o--o| ingredients : "optionally is"
  stores ||--o{ products : sells
  product_sightings ||--o| ingredient_prices : "records, when linked"
```

| Table | Holds |
|---|---|
| `products` | `id`, `store_id`, current values (`name`, `brand`, `barcode`, `category`, `package_grams`, `unit`), `ingredient_id` (nullable), `ignored_at`, `created_at`, `updated_at`, `deleted_at` |
| `product_keys` | `(store_id, key)` → `product_id`: the normalised printed name, and `code:<code>`. Replaces `product_aliases`; several printings of one product are several keys |
| `product_sightings` | one row per product line of a read receipt: `receipt_id`, `line`, `product_id`, `printed`, `quantity`, `unit`, `unit_price`, `price`, `currency`, `seen_on`, `source` (auto/ai/manual). The product's own price history, with or without an ingredient |
| `product_facts` | every value ever given to a product field: `product_id`, `field`, `value`, `source` (`receipt`, `manual`, `openfoodfacts`, `ai`), `reference` (receipt id, URL, model), `created_at`. The current value on `products` is the latest fact the user kept |

**Where a product came from** is therefore answered three ways: the sightings
(which receipts, lines, days, prices), the facts (who said each value and from
what), and `product_keys` (how it is printed).

`receipt_line_matches` and `ingredient_prices` stay: a sighting whose product has
an ingredient records the ingredient's price as today.

## How it works

- **After a read** (and after a correction): each `kind = product` line is looked
  up in `product_keys` at the receipt's store (code first, then name). Found →
  a sighting. Not found → a new product with facts from the receipt (`name` =
  printed, `barcode` = code when it looks like an EAN, `source = receipt`), its
  keys, and a sighting. Deposits, bags and fees make no product. A receipt with
  no store yet makes none; they come once it has one.
- **Linking a product to an ingredient** (from the receipt line or the product
  page) sets `products.ingredient_id` and records a price for **every** sighting
  of it, including on confirmed receipts. The rule "a store knows this printed
  name" becomes "this key's product has an ingredient".
- **Enrichment, manual:** edit fields (fact `manual`); "Look up barcode" (fact
  `openfoodfacts`, with the URL); later, "Ask AI" (fact `ai`, with the model).
  Nothing runs by itself.
- **Merge** two products of one store (the same thing printed two ways): keys,
  sightings and facts move to the one kept.
- Every product created, key learned, link and merge is a receipt effect when a
  receipt caused it, so Undo and Delete keep working.

## Open after confirming

Confirming keeps meaning "I checked the reading": the reading, the store and the
line ↔ product sightings lock. What is **not** locked, and stays listed:

| Open item | Filled later by |
|---|---|
| no transaction | rules after an import, or by hand (already so) |
| a product with no ingredient and not ignored | the product page, or the line |
| a product with no category | the product page |

Derived on read, not stored, so it can't drift. The receipt list shows
"Confirmed, N open" with a filter; the Products page shows every unknown
product across receipts. What can't be filled is dismissed: a reading whose
`payment_method` is `cash` never counts as missing a transaction (a misread
method is fixed by reopening and correcting), and a product can be ignored.

## Decisions

Settled with the user, 2026-12-10:

1. **Products are per store**, like `product_aliases` today: "MLIJEKO 2.8% 1L"
   at Lidl HR and at Konzum are two products. The barcode and the ingredient
   link them. A global catalogue is a later step if needed.
2. **Non-food is a product with a category** from a fixed list (`food`,
   `drink`, `household`, `hygiene`, `other`), extended in code. Deposits, bags
   and fees are not products.
3. **Provenance per value** (`product_facts`), not one column per product.
4. **Open items derived, never stored.** Dismissals: `products.ignored_at`; a
   cash payment in the reading. No column on receipts.
5. **Enrichment is manual.**
6. **`product_aliases` moves into `product_keys` in v29** and is dropped.

## Non-goals

- Automatic enrichment (Open Food Facts or AI run by themselves).
- Products on the phone; the phone keeps sending pictures only.
- A global cross-store product catalogue.

## Task stack

- [x] T01: Schema v29 and backfill (status:done)
  - Goal: `products`, `product_keys`, `product_sightings`, `product_facts`;
    each `product_aliases` row becomes a product
    linked to its ingredient with its keys; every read receipt with a store
    (confirmed ones included) gets its sightings; `product_aliases` dropped.
  - Boundaries: `src/db.rs` only; one `Step::Guarded` migration.
  - Done when: a copy of the live database migrates; every former alias has a
    product with the same ingredient; every product line of a receipt with a
    store has one sighting; nothing else changes.
  - Verify: migration test on a fixture; migrate a copy of the live database
    and count.
  - Evidence: `migration_v29_moves_learned_names_into_products_and_sees_every_line`; the live database copied with `.backup` and migrated with `maia migrate` (v27 → v29): 142 products (konzum 48, lidl 64, spar 30) from 205 sightings on all 41 read receipts that have a store; 202 read receipts have no store yet, so no products. The live database had no learned names to move.

- [x] T02: Matching on products (status:done)
  - Goal: `matching/products.rs` makes sightings and products after a read and a
    correction; the learned-name rule goes through `product_keys` →
    `products.ingredient_id`; manual and AI matches set the product's ingredient;
    effects for product created, key learned, linked; undo and delete still work.
  - Boundaries: `src/matching/`, `handlers/matching.rs`; the `LineView` gains
    `product` (id, name, ingredient, category).
  - Done when: existing matching tests pass unchanged in meaning; a non-food
    line gets a product and no price; a second receipt with the same printed
    name reuses the product; a correction that renames a line moves its sighting.
  - Verify: `cargo test -p maia matching`.
  - Evidence: `cargo test -p maia` 400 passed (existing matching, correction and delete tests unchanged in meaning; their checks now read `products`/`product_keys`), plus 5 `matching::catalog` tests. Sightings are derived, not effects: no "product created" effect; the learned-name effect keeps its kind with `target_table = product_keys`. Undoing a created store or deleting a receipt forgets its sightings.

- [x] T03: Product endpoints and manual enrichment (status:done)
  - Goal: `GET /products` (every row with `open`; the desktop filters and pages),
    `GET /products/:id` (facts, sightings, prices, keys),
    `PUT /products/:id` (fields → `manual` facts), `POST /products/:id/lookup`
    (Open Food Facts by barcode → `openfoodfacts` facts),
    `PUT`/`DELETE /products/:id/ingredient` (link prices every sighting, also on
    confirmed receipts), `POST /products/:id/ignore`, `/unignore`,
    `POST /products/:id/merge {into}`.
  - Boundaries: new `src/handlers/products.rs`, rules in `matching/catalog.rs`; the
    desktop reads through the server, like the receipt page.
  - Done when: each route answers and changes only what it says; linking a
    product seen on a confirmed receipt records its price there.
  - Verify: handler tests; a standalone server run (`maia serve`) over a copy
    of the live database.
  - Evidence: `matching::catalog` tests for link (prices both lines of one day at two prices, on a confirmed receipt too, then unlink takes all back), facts and refusals, ignore, merge. Standalone `maia serve` over a migrated copy of the live database: `GET /products` 142 rows; linking "PRSA PILEĆA K PLU" to Chicken Breast priced its 17 lines (6 price rows, one per day), unlinking left none (first run left 11: same-day lines must be undone newest first, fixed); bad category 400, no barcode 400, unknown id 404; merge moved keys and sightings and the merged id answers 404; ignore closes it. `cargo test -p maia` 404 passed. Open Food Facts itself not called.

- [x] T04: Open after confirming (status:done)
  - Goal: `GET /receipt-pictures/progress` reports open items for confirmed
    receipts too (a cash reading is never missing a transaction); the lock
    lets a confirmed receipt's products be linked.
  - Boundaries: `handlers/matching.rs`, `handlers/receipt_confirm.rs`.
  - Done when: a confirmed receipt with an unknown product or no transaction is
    listed as open; linking the product or the transaction clears it; a cash reading has no transaction item.
  - Verify: handler tests.
  - Evidence: `a_confirmed_receipt_lists_what_it_leaves_open_until_it_is_filled_in` (no transaction and 2 open products; linking and ignoring clear the products; a cash reading clears the transaction). `GET /receipt-pictures/progress` answers `stillOpen` on the live copy (empty: no receipt is confirmed there yet). No lock change was needed: products are changed on `/products`, which never goes through a receipt's lock.

- [x] T05: Desktop (status:done)
  - Goal: a Products page (paged table, stages All / Unknown / Ignored, store and
    category filters) and a product page (values with their source, edit,
    Look up barcode, link ingredient, ignore, merge; sightings with links to the
    receipts; price history). The receipt page shows each line's product and
    opens it. The receipt list shows "Confirmed, N open" and filters on it; the
    payment step says "Paid in cash" when the reading does. Every new button has a hint.
  - Boundaries: `desktop/src/views/products*.ts`, `views/receipts/`, `lib/`.
  - Done when: an unknown product can be found, enriched and linked without
    opening its receipt; the receipt's open count drops.
  - Verify: `tsc`, `vitest`, the views driven headless with a stubbed invoke.
  - Evidence: `tsc` clean, `vitest` 314 passed (`lib/products.test.ts`; `receiptProgress.test.ts` for "Confirmed, 2 products to identify", "Confirmed, 2 open" and cash). Built UI driven in headless chromium with invoke stubbed by answers captured from the standalone server: Products opens on "Needs you" (139 of 141, 20 a page), the product page shows state, six buttons all with hints, values, "Printed as", 17 sightings and the facts with their sources; the receipt page shows product links ("needs a category", "product"). Screenshots checked. The pickers and the Edit form were not clicked through; the price history is the sightings table, not a chart. Found while checking: linking set the category without a fact (fixed: now a fact with reference `ingredient <id>`).

- [x] T06: Validation and cleanup (status:done)
  - Goal: everything above checked together; context made current.
  - Done when: `cargo test`, `cargo clippy`, `tsc`, `vitest` pass; a standalone
    server over a migrated copy of the live database lists products and links
    one; `context/receipts/products.md` written, `matching.md` and
    `reading.md` updated (no `product_aliases`, open after confirming, the
    button table), `context-map.md` and `glossary.md` updated; this plan marked
    done.
  - Evidence: `cargo test -p maia` 405 passed; `tsc` clean; `vitest` 314 passed; standalone server over a migrated live copy listed 142 products and linked one (17 lines priced), unlinked it (0 left). `cargo clippy` could not run: `utoipa-swagger-ui` fails to compile under clippy (in and out of the dev shell), a dependency this change does not touch. `receipts/products.md` written; `matching.md` (Lines, Confirming, progress, list stages, buttons, code table), `glossary.md`, `context-map.md`, `overview.md` updated; `reading.md` needed no change.

## Risks

- The backfill names products by their printed, abbreviated text: the Unknown
  list may be long at first. Merge and ignore exist for that.
- Linking on confirmed receipts writes prices to receipts the user considered
  done; each is an effect of the link and can be undone.
