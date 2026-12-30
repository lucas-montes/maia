# Suggestions

What a matcher proposes and the user accepts or rejects (`src/suggestions.rs`,
v46; routes `src/handlers/suggestions.rs`). Only sure rules apply on their own
([matching.md](matching.md)); everything else becomes a suggestion. The free
steps below write them; the model and Open Food Facts steps are T15–T16 of
`plans/workflows-and-matching.md`; the desktop page is T17.

## The free matching steps (`matching::sweep`, `workflows::matching`)

| Step | Does |
|---|---|
| `match_rules` | `matching::run_all`: every read receipt's store, transaction and lines, by the rules |
| `match_other_stores` | for each product that still needs an ingredient (live, not ignored, food, drink or no category): the same barcode on a linked product of another store **links** it (`auto`, the sure rule), taking that product's category first when it has none; else the same brand and normalised name is suggested (origin `rule`); other stores' products that are different ingredients give nothing |
| `match_likeness` | the same products scored as the receipt page scores a line (`products::ingredient_score`, `products::likely`): the best at `LIKELY_INGREDIENT` (0.5) or above is suggested (origin `likeness`, confidence the score up to 1), unless another scores the same, or it shares one word with a longer printing (the page still offers that one) |
| `payments_missed` | each read receipt without a transaction, not cash (`transactions::missed`): live expenses within ±30 days failing one hard test (the exact amount posted late at the receipt's shop; the right days and up to a tenth off; another currency, the right days, within 3% at the day's FX rate); the nearest (a percent off counts as a day) is suggested (origin `rule`, the failed test as the reason) when no other free one is within a day of it; otherwise the reason alone ("nothing near 20.00 EUR within ±30 days", "the nearest, … has another receipt", "… and … are as near") in the run's summary (`unpaid`) |

Each step's summary has its counts (`linked`, `suggested`, `conflicting`,
`tied`, `oneWord`, `priced`). The seeded matching workflows are T17.

## Table `suggestions`

`id`, `kind`, `target_table`/`target_id`, `value_json` (one key per kind),
`confidence`, `reason`, `origin` (`rule`, `likeness`, `model`,
`openfoodfacts`), `model`, `fingerprint` (what was asked, so a model step does
not ask again), `state` (`open`, `accepted`, `rejected`, `stale`), `run_id`
(the workflow run), `created_at`, `decided_at`. At most one open row per
(kind, target, value).

| Kind | Target | Value | Accepting calls |
|---|---|---|---|
| `product.ingredient` | `products` | `{ingredientId}` | `catalog::link` (prices every line, food if no category) |
| `product.name`, `.brand`, `.barcode`, `.category`, `.package` | `products` | `{value}` | `catalog::set_fields` (the same checks as `PUT /products/:id`) |
| `receipt.transaction` | `receipts` | `{transactionId}` | `receipt_links::link_in` (both ends, an effect of the receipt) |

## Rules

- **Writing** (`suggestions::suggest`): skipped when the same one is open or
  was rejected (a rejection is remembered for good), or when its target is
  already done; it first marks open ones stale (`sweep`).
- **Stale:** the target is gone (deleted, merged away, ignored), already done
  (a product with an ingredient, or with a value in that field; a name equal
  to the one proposed; a receipt with a transaction), or what it names is gone
  (the ingredient; a transaction deleted or held by a live receipt). `GET
  /suggestions` sweeps first; accepting finds it too, marks it and answers
  `409`.
- **Accepting** runs in one transaction with source `ai` for a `model` origin
  and `auto` for the rest, so effects, facts and prices are as the manual
  route makes them. The events it made get `suggestion_id` and a model's name
  (`actor`); a model's fact has the model as its reference, and a receipt
  link's effects are filed under it (`effects::tag_model`). Then the
  suggestion is `accepted` with its own `suggestion.accepted` event (actor
  the user, data: kind, target, value, origin, model).
- **Rejecting:** `rejected`, `suggestion.rejected`; nothing else changes.
- Only an open one can be decided: otherwise `409`. A value the manual route
  refuses (not a barcode, not a package size) is `400` and stays open.

## API

| Route | Does |
|---|---|
| `GET /suggestions?kind&state&origin&page&perPage` | newest first; `state` defaults to `open` (`all` for every one); rows have `targetLabel` (product · shop, a receipt's shop) and `valueLabel` (ingredient name; a transaction's day · note · amount); with `kinds` and `open` (open count per kind) |
| `POST /suggestions/:id/accept` | `{suggestion, priced?}` |
| `POST /suggestions/:id/reject` | `{suggestion}` |
| `POST /suggestions/decide {accept: [ids], reject: [ids]}` | each in its own transaction; `{accepted, rejected, refused: [{id, status, message}], priced}` |
