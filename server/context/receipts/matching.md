# Receipts: reading and matching

A receipt is **not an expense**. It is its own thing: the picture, what the
reader read off it, and what the server matched it to. Transactions come from
statements only. A receipt is at most linked to one, and a receipt paid in
cash (or whose statement isn't imported yet) simply stays unlinked.

Which model reads a receipt, what is
saved about it and the path to a transaction, step by step: [reading.md](reading.md).

## Who does what

- **The phone** photographs a receipt and sends it
  (`POST /receipt-pictures/upload`). Once the server accepts it (`202`), the
  phone hard-deletes its row and image, with no tombstone and no log. It never
  reads a parse and creates nothing.
  The sync screen's "Receipts" push sends every receipt still on the phone
  the same way. Its "Ingredients" push sends the stores, then each live
  ingredient with its pictures and prices (`POST /ingredients`). The server
  never revives an ingredient or price it deleted (an undone match stays
  undone), never overwrites a price a receipt made, and skips a price that
  clashes with one it already has at that store and moment.
- **The server** reads the receipt, then matches its store, its transaction
  and its lines (`src/matching`). It never books anything.
- **The desktop** shows the receipt's page and sends the user's choices
  back. Its only matching logic is the order of its offline picker
  (`lib/receiptCandidates.ts`).

## The reading (schema v2)

`receipt_ocr::ParsedReceipt` is everything the receipt prints. The schema is
hand-written for Gemini's `responseSchema`, because it needs `nullable` and
`enum`. Keys are snake_case. Only `merchant`, `date`, `total`, `currency` and
each item's `name`, `price` and `currency` are required, so a v1 reading
still reads.

| Group | Fields |
|---|---|
| issuer | `merchant` (legal name), `brand`, `tax_id`, `tax_id_kind` (oib, siret, siren, vat, other), `vat_number`, `address`, `city`, `postcode`, `country` (ISO 2), `branch`, `website`, `phone` |
| sale | `date`, `receipt_number`, `payment_method` (card, cash, other), `card_last4`, `subtotal`, `total`, `currency`, `vat[]` (`code`, `rate`, `base`, `amount`), `discounts[]` (receipt-wide), `loyalty` |
| item | `name`, `quantity`, `unit` (pcs, kg, g, l, ml, m), `unit_price`, `price` (line total after its own discount), `discount`, `vat_rate`, `vat_code` (the letter printed for its rate), `code`, `kind` (product, deposit, bag, fee, other) |

`POST /receipt-pictures/:id/parse` reads a stored receipt again, for the
desktop's "Read again". A failed re-read keeps the reading it had, and a
failed parse always leaves the `parsing` status.

## Rules every matcher follows

1. **It acts only with one candidate.** Otherwise it suggests.
2. **Every decision records who made it.** That is `auto` (a rule), `ai` (an
   accepted AI proposal) or `manual`. A rule never overrides `ai` or `manual`.
3. **Every change is a receipt effect.** It is a row in `receipt_effects`,
   written in the same database transaction as the change, with `before` and
   `after`. The receipt's page lists them, and each can be opened, edited and
   undone.
4. **An undo is remembered.** It writes a row to `receipt_rejections`, so the
   rule doesn't redo it. Undoing a price also forgets the learned name.
5. **One normaliser** (`matching/text.rs`) for merchant names, descriptions
   and printed names. It lower-cases, folds diacritics, and drops legal forms
   (`d.o.o.`, `SAS`), card boilerplate (`Paiement par carte X6510`) and bare
   numbers.

Matching runs after a parse (`run_ocr`), after a statement import (both
import handlers run `matching::run_all`), on `POST /receipt-pictures/:id/match`,
and on the backfill `POST /receipt-pictures/match`. It is idempotent. Each receipt
is matched under its own savepoint: one that fails keeps why in
`receipts.match_error` and does not stop the others. The matching workflows (Match a
read receipt, Match after an import, Nightly matching; [workflows.md](../workflows.md)) run
the rules again with the steps that suggest ([suggestions.md](suggestions.md)).

## Stores

A store is a chain in one country, so Lidl Hrvatska and Lidl France are two
stores. What identifies a store lives on `stores` itself (migration v16):
`brand`, `legal_name`, `country`, `tax_id` (unique among live stores),
`tax_id_kind`, `vat_number`, `address`, `city`, `postcode`, `website`, and
`details_source`.

**Resolution**, strongest first:

1. The tax or VAT number. A VAT number's digits match the national number.
2. A learned name (`store_aliases`, the normalised merchant), unless the
   store's own tax number or country contradicts the receipt.
3. Exactly one store of the brand that nothing contradicts.

Resolving fills the store's **empty** identifier columns from the reading. A
filled one is never overwritten, because a different value means a
different shop.

**Recommendations** are computed on read and accepted from the receipt's page:

| Kind | When | Accepting it |
|---|---|---|
| `rename` | the store is named only by its brand (`lidl` → `Lidl Hrvatska`), and all its receipts say one country | renames the store |
| `newStore` | no store fits; `conflictsWith` names a store of the same brand that the receipt's country or tax number rules out | creates a store from the reading |
| `sameStore` | a likely store the rules could not settle | puts the receipt on that store |

**Sync:** `push_stores` only adds stores. It names a placeholder (a store
named after its own id), but it never renames or revives a store the server
owns. The pull still sends only `id`/`name`.

## Transactions

**Hard tests:**
- a live expense that is not a trade, and is free of any other live receipt;
- exactly the receipt's total, in the receipt's currency (another currency is
  a suggestion only);
- the purchase day within ±1 day of the receipt's. That is the `dd/mm` in a
  card description, with the year rolled back across New Year. Without one,
  the posting date must fall from the day before the receipt to 5 days after;
- not a rejected pair.

**Automatic link:** exactly one transaction passes, and:
- its shop name or card digits match, or it is the only expense of that
  amount within a week;
- a `cash` receipt never lands on a card payment;
- the pairing is mutual: no other waiting receipt passes for that
  transaction.

Linking goes through `receipt_links::link_in` with its source. Moving off a
link the rules or the AI made rejects that pair. A receipt on its own old
draft moves to the real transaction, and the draft is deleted.

## Lines

On a receipt with a store, a sold line is a **product** of that store, food or
not ([products.md](products.md)): the one the store knows by its code or
printed name, else one the user links or creates on the receipt page. A line
without one is open. Ingredients are linked to products, not to lines, on the
product page; a line whose product has one is priced as it. The older
per-line ingredient match below is what Improve with AI and products linked
to an ingredient use. What is trusted is what
the user already matched at the same store: every manual or AI match links the
line's product (found under the normalised printed name, or `code:<code>`) to
the ingredient, with its package in grams (none given leaves the product's
package as it is: one its receipts gave, or one in ml). Later receipts from the
store price lines whose product has an ingredient automatically. The same barcode on a
product linked at another store links by itself (step `match_other_stores`); a name that
merely looks alike, or a matching brand and name, is only suggested.

**Price:** the line total after its own discount.
- A weighed line (`kg`, `g`, `l`, `ml`) records its weight as the
  price's `package_grams`.
- A counted line records the unit price, with the package from the product
  (only one in grams), the match, or the ingredient's last known one.
- It is recorded at noon on the receipt's day, one observation per
  ingredient, store and day.

`receipt_line_matches` records which line made which price, and a re-parse
that changes a line's printed name makes its match stale. Deposits, bags and
fees are never matched.

## Correcting a reading

`PUT /receipt-pictures/:id/reading {base, reading, from}`
(`src/matching/correct.rs`; the desktop's forms are in `views/receipts/correct.ts`,
their logic in `lib/receiptEdit.ts`). `base` is the `parsed_json` it was made from,
and `from` says which of its lines each line was (null for a new one). A
reading that changed meanwhile, is being read, or is confirmed answers `409`.

What came of the misread values follows, in one transaction:

| Corrected | What follows |
|---|---|
| a line | it stays matched, and its price is recorded again; a new name is learned |
| a line removed, or no longer a product | its price goes |
| the date | the prices move to that day |
| the shop, its country or tax number | what the misread values taught the store is taken back; an automatic store is looked for again, a chosen one is kept and taught the right values |
| the total, date or currency | an automatic link that no longer passes is dropped, and the rules look again; a link by hand or AI stays |

A price edited by hand is left alone. If no store fits any more, the matched
lines whose price needs one are open again.

`receipts.model_json` (v23) keeps what the model read while the reading is
corrected, and is NULL when the reading is the model's own. No reading again,
with any strategy, replaces a correction. The
desktop corrects one line, the date, the total or the payment method in place,
and anything else in Compare: a value typed into the final or taken from a
model reading, or the final edited as JSON, saved as a correction (see
[reading.md](reading.md#comparing-readings)). Only the model's own reading is
kept apart (`model_json`); earlier corrections are not.

## Confirming a receipt

`receipts.confirmed_at` (v22) says the user checked the receipt and it is
done. NULL is still to review. `POST /receipt-pictures/:id/confirm` and
`/reopen` (`src/handlers/receipt_confirm.rs`) replaced archive and restore.

- **Confirming** needs a reading and no read in progress. The desktop asks
  first when it has an issue that is not `info`, but allows it: a cash
  receipt never gets a transaction, and not every line is food.
- **Locked:** the reading, the store, the lines, undo and an existing link.
  The rules skip them, "Read again" and the page's actions answer `409`, and a
  phone sending the receipt again is accepted and ignored.
- **Not locked:** a receipt without a transaction can still be given one, by
  the rules after a later import or by hand. Its products: linking one to an
  ingredient on the Products page prices its lines here too. Deleting also
  works. What is still open is listed (see [products.md](products.md#open-after-confirming)).
- **The picture** moves to `<archive dir>/<id>/receipt.<ext>` with a
  `receipt.json` of the reading, store and model as confirmed. Reopening moves
  it back. A missing picture blocks neither.
- **Comparing models:** a confirmed receipt without `model_json` was read right
  the first time, as far as the user checked.

```sql
SELECT parsed_model, count(*) AS confirmed, sum(model_json IS NULL) AS right_first_time
  FROM receipts WHERE deleted_at IS NULL AND confirmed_at IS NOT NULL GROUP BY parsed_model;
```

## Deleting a receipt

`POST /receipt-pictures/:id/delete {undo: [effectId]}`
(`src/handlers/receipt_delete.rs`). The receipt (soft delete, like every row),
its picture and its transaction link always go. The transaction stays.

Everything else the receipt did stays unless its effect is in `undo`. The
desktop offers these as a checklist: prices ticked, learned names and stores
not. Here undoing a price leaves the learned name, unlike Undo on the page, so
that each choice stands alone. Prices and names are undone before stores,
whatever the order sent. If one cannot be undone (edited since, or a store
still in use), the answer is `409` and nothing is deleted.

Afterwards the rules run over the other receipts, so a second copy can take
the transaction. The row, its reading and its `receipt_readings` stay in the
database, hidden.

## Improve with AI

`POST /receipt-pictures/:id/assist` sends the model the reading, the stores,
the candidate transactions, the ingredients and the store's learned names. It
gets back proposals for the store, the transaction and each line, each with a
confidence and a reason. Proposals naming an unknown id are dropped. Nothing
is applied; accepting one uses the same endpoint as a manual choice with
`source: "ai"`. The desktop no longer offers it (2026-12-11).

## Endpoints

| Route | Does |
|---|---|
| `GET /receipt-pictures/:id/matching` | the page: reading, `readBy`, `issues` ([reading.md](reading.md#issues)), `readWith` (the receipt strategies), `readState`, reading attempts, store, `storeSource`, recommendations, `transactionId`, `linkSource`, candidates, lines, effects with target labels |
| `GET /receipt-pictures/progress` | for the desktop's list: who is being read (`reading`, with `elapsedMs` and `model`), who waits, in order (`waiting`), the model each waits for (`waitingFor`), and what is wrong or open on each receipt that was read (`issues`, by receipt id: [reading.md](reading.md#issues)) |
| `POST /receipt-pictures/:id/match`, `POST /receipt-pictures/match` | run the rules on one receipt, or on all |
| `PUT /receipt-pictures/:id/store {storeId, source?}` / `POST … {name?, details?, source?}` | choose a store, or create one from the reading; `details` (camelCase columns, as `PUT /stores/:id/details`) replace the read identifiers, null or "" leaves one empty; the printed name is learned either way |
| `PUT`/`DELETE /receipt-pictures/:id/transaction` | link (`{transactionId, source?}`) or unlink |
| `PUT`/`DELETE /receipt-pictures/:id/lines/:line` | match a line (`{ingredientId, packageGrams?, sourceUrl?, source?}`), or unmatch it and forget the name (Improve with AI) |
| `PUT`/`POST`/`DELETE /receipt-pictures/:id/lines/:line/product` | the line's product: link one of the store's (`{productId}`), create one (`{name, category}`), or unlink it; confirmed receipts too ([products.md](products.md)) |
| `POST /receipt-pictures/:id/effects/:effect/undo` | undo one effect; `409` when its target changed since |
| `POST /receipt-pictures/:id/assist` | AI proposals |
| `PUT /receipt-pictures/:id/reading` | correct what was read; also how Compare saves the final |
| `POST /receipt-pictures/:id/parse` | read again with the strategy that reads new receipts |
| `POST /receipt-pictures/read {ids, strategy?}` | read one or many receipts with a strategy, step by step; `accepted` and `refused` ([reading.md](reading.md#strategies)) |
| `POST /receipt-pictures/:id/confirm`, `/reopen` | lock a checked receipt and file its picture, or unlock it |
| `POST /receipt-pictures/:id/delete {undo}` | delete the receipt and its picture, and undo the chosen effects |
| `GET /receipt-pictures/:id/readings` | every attempt at reading it, with the model's raw text |
| `PUT /stores/:id/name {name, receiptId?}`, `PUT /stores/:id/details` | rename a store (an effect when `receiptId` is given), or edit its identifiers |
| `GET /receipt-effects?table=&id=` | the receipts that changed a row (back links) |
| `GET /models/health`, `POST /models/:id/health/reset` | each model's cool-down and load; "Try now" |

## The desktop

- **Receipt list** (`views/receipts/list.ts`, `lib/receiptProgress.ts`, on the
  shared `ui/queuePage.ts`): one table with the stages All, Needs you (failed and
  to review), Not read (failed), Being read, Still open (confirmed, but without
  a transaction or with products to identify: "Confirmed, 2 open") and Confirmed. A reading
  that says cash never counts as missing a transaction. Each row shows **JSONs**,
  its usable model readings (`maia_read::receipts` `readings`: `receipt_readings`
  rows `ok` with JSON, no transcripts or merges; sortable, hidden when narrow), its steps (uploaded, read,
  matched, confirmed), its **Status** (what is happening or missing), and a
  button for the next step. The **Issue** filter (tick boxes with counts, any
  of them) narrows to receipts with an issue (`ISSUES` in
  `lib/receiptIssues.ts`, by the server's codes), a picture that could not be
  read, or a last read that failed beside an earlier reading. Status names the
  worst issue and counts the others; its tooltip has them all.
  **Reading many again:** a row whose picture is stored, not being read and not
  confirmed (`canReadAgain` in `views/receipts/data.ts`) has a tick box. Shift
  ticks a run, the header box the page, "Tick all N shown" everything the stage,
  status, issue and search show; ticks hold across pages, but a row filtered out, gone
  or being read is unticked (`ui/selection.ts`), and Escape clears them. A bar
  under the table says how many and offers **Read ▾**: a menu of the receipt
  strategies (`pickStrategy`), then one question naming the strategy and its
  logic, then one `POST /receipt-pictures/read {ids, strategy}` for all of them
  (`readWithStrategy`), with a toast of how many were sent and why any were
  refused. A status
  filter (the last step done, or "Not uploaded") and a click on the steps header
  (ascending, descending, off) narrow and order the rows. The rows
  come from the database and the rest from `GET /receipt-pictures/progress`;
  without the server no row is called ready to confirm. It refreshes every 3
  seconds while a receipt is being read, otherwise every 15.
- **Receipt page** (`views/receipts/detail.ts`, `compareView.ts`, `pickers.ts`;
  pure helpers in `lib/receiptFacts.ts`, `lib/receiptCompare.ts`,
  `lib/receiptCandidates.ts`, `lib/modelChoice.ts`): on top only Previous/Next,
  **Read ▾** (the strategy menu; it names the models of each that rest now and
  greys out one that cannot run), **Compare readings · N**, Match again, and
  Confirm and next (Reopen when confirmed; Read ▾ is the main button when never
  read). While it is read, the page says by which strategy. Under the
  buttons: a last read that failed, matching that failed (with Match again), and
  the issues no block shows; the others stand in their block. On the left the
  picture and the **final JSON** (the current reading, with the user's fixes),
  each on its own, with Edit and Compare with models. The picture zooms where it
  stands (`ui/zoomPan.ts`): the wheel at the pointer, a drag moves it,
  double-click zooms into a spot, −/+/Fit in its corner; nothing opens over the page. On the right, as
  blocks:
  - **Shop:** found (who decided, its identifiers; "This receipt knows more" offers
    to fill the store's empty identifiers from the reading, `PUT
    /stores/:id/details`, never overwriting); likely (`sameStore`: "Is it X?");
    none (`newStore`: "New shop: X" with what the receipt says, or "New shop…"); a
    rename hint. Creating one opens a form with every field it is made with
    (name, legal name, brand, country, tax number and kind, VAT number, address,
    postcode, city, website), filled in from the reading, to correct or clear
    first; what it shows is what the store gets (`askNewShop`).
  - **Date:** red with why when it has the `date` issue, and a "Use <day>" fix for a misread year
    (`dateDoubt`). Change fixes the day. Fixes are corrections (`PUT …/reading`).
  - **Lines:** printed name, what it is (the product, linked, with Change; a
    likely product as "X? Use / Something else…"; else a field that finds the
    store's products or creates one; "Choose the shop first" without a store;
    the kind for deposits, bags and fees), price, Edit. Edit opens the line in
    place: as read (name, quantity, unit, prices, "This line is") and what it
    is (the same, plus Not this product), with Remove line, Cancel, Done.
    "Settle N open lines" walks the lines without a product in a product
    picker, with Create product (Alt+N) and Skip (Alt+S). See
    [products.md](products.md#the-desktop).
  - **Total:** printed, the sum of the lines less receipt-wide discounts, and
    the difference, red when they disagree (`totals` in `lib/receiptFacts.ts`);
    "Use <sum>" when no total was read. With any discount it reads before
    discounts, the discounts (on how many lines, on the receipt), with the
    discounts (and the printed total), and whether they match. A receipt-wide
    discount that is a line's own again, or the sum of the lines' discounts
    ("Ukupan popust"), is counted once and said so (`splitDiscounts`), unless
    counting it is what makes the total. A discounted line shows its price
    before (struck through) and the discount beside what it cost.
  - **Payment:** the method as the receipt says it (Change corrects it) and the
    transaction apart: linked (Change, Unlink, Open), open ("linked by itself
    when a statement brings it"; the server's candidates and Search…), or none
    expected for cash ("Link one anyway…"). Open is never taken for cash.
    Search… is a dialog with amount (exact, ±1, any), days (±7, ±30, any),
    account and words; each row says why it fits, and one held by another
    receipt is shown but cannot be picked (`searchPayments`). A misread date is
    searched around its likely fix.
  - **Details:** what else the receipt prints (number, issuer, tax and VAT
    numbers, address, branch, website, subtotal, VAT, discounts, loyalty) and
    the file (where the picture is, on the phone, sent, read by, attempts, id),
    with History (effects with Open, Edit and Undo, and each reading attempt)
    and Delete.
  - **Compare** replaces the blocks: the final beside one model reading (newest
    first, chosen in a list), only what differs; a field is typed into the final
    or taken across with ←, a line, VAT row or discount taken or kept. A JSON tab
    edits the final as text beside the model's JSON; its lines are paired with
    the base's by likeness (`fromJsonText`), so matched lines keep their
    ingredient. Save final sends `PUT …/reading`.
- **Hints:** every button on the list and the page says on hover what it does
  and when to use it (`ButtonSpec.hint` in `ui/parts.ts`, a `title`).
- **Open** goes to the address of the store, transaction or ingredient
  (`lib/address.ts`).
- **Back links:** the Stores view edits identifiers and links to the
  receipts behind a store. Transactions and ingredient prices link back to
  their receipt.
- The desktop no longer asks the AI (`POST …/assist` has no button).

## Buttons

What each desktop button does and when to use it. The hover hints say the same.

**Receipt list** (`views/receipts/list.ts`)

| Button | Does | Use it |
|---|---|---|
| Import pictures | uploads the chosen pictures; each is read and matched | new receipts on this computer |
| Import a folder | sends every picture in a folder and its subfolders, skipping ones already sent | an old phone backup |
| Read / Read again (row) | reads the picture with the strategy that reads new receipts (`POST /:id/parse`) | not read yet, or reading failed (timeout, busy model) |
| Check (row) | opens the receipt | the rules left something open |
| Confirm (row) | confirms as is | everything is matched |
| Read ▾ (bulk) | reads every ticked receipt with the strategy chosen, after one question; every answer kept, the current replaced only by a better one, never over a correction | to compare models on a batch, a misread batch, or one with missing lines, totals or shops |
| Tick all N shown / Clear | ticks every row the stage, status, issue and search show / unticks (Escape) | |

**Receipt page, top** (`views/receipts/detail.ts`, `head`)

| Button | Does | Use it |
|---|---|---|
| Previous / Next | the receipt before or after, among those that need you | |
| Read ▾ | a menu of the receipt strategies, each with its logic and resting models; `POST /read {ids: [id], strategy}`; every answer kept, the final replaced only by a better one, never over a correction | to try other models, or when the reading misses too much |
| Compare readings · N | the final beside each model's reading | after reading with several models |
| Match again | runs the rules for shop, transaction and lines; choices stay | after a statement import, new ingredients or shops |
| Confirm / Confirm and next | locks it, files the picture, then the next one that needs you | shop, lines and payment look right |
| Reopen | unlocks it, picture back out of the archive | to change a confirmed receipt |
| Read | first reading | the picture was stored but never read |
| Save final / Cancel | in Compare: saves the final as a correction / leaves | |

**Final JSON** — Edit (Compare's JSON tab), Compare with models (its Fields tab).

**Shop** — Change (another shop; the rules won't pick the old one again), Rename (everywhere), Open, Add to the shop (fill its empty identifiers), Rename to "…" (brand-only name), Yes, X (`sameStore`), Another…, Create it (`newStore`), It's one I have…, Choose….

**Date** — Change (a correction), Use <day> (the likely fix).

**Lines** — Use (the likely product), Something else… / Change (the line's field: find one of the store's products, or Create product with a name and category), Choose the shop first, Edit (the line in place), Settle N open lines. In the line: the same, Not this product (the store forgets the printing), Remove line, Cancel, Done.

**Total** — Change, Use <sum>.

**Payment** — Change (the method, a correction), Search… / Link one anyway… (the payment search), a candidate (link it), Change (another; the old pair is rejected), Unlink (transaction stays), Open.

**Details** — History · N (effects: Open, Edit, Undo, Show/Hide undone; each reading attempt), Delete receipt.

**Products page** (`views/product.ts`) — Edit (name, brand, barcode, category, package; each a `manual` fact), Look up barcode (Open Food Facts; asks for one when the product has none; name, brand and barcode become `openfoodfacts` facts), Choose / Change ingredient (prices every line it was seen on, confirmed receipts too), New ingredient (filled from the lookup when there was one, then linked), Unlink (its prices go, except edited ones), Merge into… (same shop; this one goes), Ignore / Stop ignoring. On a receipt line, the product's name opens it.

## Where the code lives

| Concern | File |
|---|---|
| reading schema | `src/receipt_ocr.rs` |
| parse, re-parse, after-parse matching | `src/handlers/receipt_ocr.rs` |
| normaliser, purchase day | `src/matching/text.rs` |
| stores, recommendations | `src/matching/stores.rs` |
| transactions | `src/matching/transactions.rs`, `src/receipt_links.rs` |
| lines and prices | `src/matching/products.rs`; products, sightings, facts: `src/matching/catalog.rs` |
| effects, undo, rejections | `src/matching/effects.rs` |
| AI proposals | `src/matching/assist.rs`, `ai/src/model.rs` (`generate_json`) |
| matching steps and suggestions | `src/matching/sweep.rs` (other stores, likeness, missed payments; the rules are `matching::run_all`), `model_match.rs`, `off_lookup.rs`, `src/suggestions.rs`, `src/workflows/matching.rs`; v45 package sizes, v46 `suggestions`, v47 Open Food Facts search cache |
| endpoints | `src/handlers/matching.rs`, `src/handlers/receipts.rs`, `src/handlers/products.rs` |
| tables | `src/db.rs` v16 (store identifiers, `store_aliases`, `receipt_rejections`, `receipt_effects`, receipt columns), v17 (`receipt_line_matches`) and v29 (`products`, `product_keys`, `product_sightings`, `product_facts`, replacing v17's `product_aliases`) |
| desktop | `desktop/src/views/receipts/`, `views/stores.ts`, `views/products.ts`, `views/product.ts`; `lib/products.ts`, `lib/receiptPage.ts`, `receiptFacts.ts`, `receiptCompare.ts`, `receiptCandidates.ts`, `receiptSteps.ts`, `receiptProgress.ts`, `receiptReading.ts`, `receiptEdit.ts` |
| phone | mobile `lib/src/budget/services/budget_sync.dart` (`send`) |

See also: [account-tree.md](../statements/account-tree.md),
[overview.md](../overview.md), [context-map.md](../context-map.md)
