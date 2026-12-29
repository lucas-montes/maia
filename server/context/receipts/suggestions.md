# Suggestions

What a matcher proposes and the user accepts or rejects (`src/suggestions.rs`,
v46; routes `src/handlers/suggestions.rs`). Only sure rules apply on their own
([matching.md](matching.md)); everything else becomes a suggestion. No matcher
writes them yet: T14–T16 of `plans/workflows-and-matching.md`; the desktop page
is T17.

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
