# Suggestions

What a matcher proposes and the user accepts or rejects (`src/suggestions.rs`,
v46; routes `src/handlers/suggestions.rs`). Only sure rules apply on their own
([matching.md](matching.md)); everything else becomes a suggestion. The free
steps, the model step and the Open Food Facts step below write them, run by
the seeded matching workflows; the desktop's Suggestions page decides them
(`context/desktop/ui.md`).

## The free matching steps (`matching::sweep`, `workflows::matching`)

| Step | Does |
|---|---|
| `match_rules` | `matching::run_all`: every read receipt's store, transaction and lines, by the rules |
| `match_other_stores` | for each product that still needs an ingredient (live, not ignored, food, drink or no category): the same barcode on a linked product of another store **links** it (`auto`, the sure rule), taking that product's category first when it has none; else the same brand and normalised name is suggested (origin `rule`); other stores' products that are different ingredients give nothing |
| `match_likeness` | the same products scored as the receipt page scores a line (`products::ingredient_score`, `products::likely`): the best at `LIKELY_INGREDIENT` (0.5) or above is suggested (origin `likeness`, confidence the score up to 1), unless another scores the same, or it shares one word with a longer printing (the page still offers that one) |
| `payments_missed` | each read receipt without a transaction, not cash (`transactions::missed`): live expenses within ±30 days failing one hard test (the exact amount posted late at the receipt's shop; the right days and up to a tenth off; another currency, the right days, within 3% at the day's FX rate); the nearest (a percent off counts as a day) is suggested (origin `rule`, the failed test as the reason) when no other free one is within a day of it; otherwise the reason alone ("nothing near 20.00 EUR within ±30 days", "the nearest, … has another receipt", "… and … are as near") in the run's summary (`unpaid`) |

Each step's summary has its counts (`linked`, `suggested`, `conflicting`,
`tied`, `oneWord`, `priced`). The seeded matching workflows are T17.

## The matching workflows (`workflows::matching::seed`, made at start)

| Workflow | Trigger | Steps |
|---|---|---|
| Match a read receipt (`match-read-receipt`) | `receipt.read` | `match_rules`, `match_other_stores`, `match_likeness` |
| Match after an import (`match-after-import`) | `statement.imported` | `match_rules`, `payments_missed` |
| Nightly matching (`nightly-matching`) | "Read what is left" finished, whatever it changed | the four above, `match_model`, `lookup_openfoodfacts` |

All start on; one already there is left as it is. Each ends with
`matching_coverage` (`maia_read::suggestions::coverage`), which changes nothing:
its summary has `linkedPercent` (food, drink and not-yet-known products with
an ingredient), `categoryPercent`, `packagePercent`, `pricedPercent` (their
receipt lines), `receiptsWithoutTransaction` and `openSuggestions`.
`maia_read::suggestions` also gives `open` (by target table; the Overview's
Waiting, the sidebar, the Products page) and `decided` (accepted and rejected
per kind, origin and model), read by the desktop's `get_suggestion_counts`.

## The model step: `match_model` (`matching::model_match`)

- **Open products:** live, not ignored, lacking a category, a brand, a package
  size, or (food, drink or no category) an ingredient. Asked a store at a
  time, `batchSize` (20) a call, at most `maxBatches` (10) calls a run,
  through the `receipt_matching` route; before each call some model of the
  chain must still be affordable today, else the run stops (`outOfBudget`).
- **Asked once:** each product in an answered call gets a `product.asked`
  signal (about `products`/id, `run_id`, data `{fingerprint, model}`); the
  fingerprint hashes its name, brand, barcode, category, package and whether
  it has an ingredient. One asked as it is now is skipped, so a stopped run
  (calls used, a restart) carries on with the rest; it is asked again when
  its values change or the signal is pruned (signal retention, 30 days).
- **The prompt:** the shop, the categories, each product (name, other
  printings, values, `needs`) and up to 400 ingredients (id, name, brand).
- **The answer** becomes suggestions (origin `model`, the model, the
  fingerprint, confidence and reason), only for what the product lacks: a
  category from the list, a name that differs, a brand, a package that
  parses (`Package`), an ingredient id from the list or a new ingredient
  (`product.new_ingredient`), the last two for food and drink only. Anything
  else is dropped and counted. Nothing is applied.
- **Summary:** `asked`, `calls`, `suggested`, `dropped`, `left`, `stopped`
  (`noModel`, `outOfBudget`, `maxBatches`), `model`. Failed attempts go in
  `model_errors` (source `products:<store>`); a call no model answered fails
  the run, unless every model refused for the day's limits.

## Open Food Facts by name: `lookup_openfoodfacts` (`matching::off_lookup`)

- **Searched:** food, drink or not-yet-known products, live, not ignored,
  lacking a barcode, brand, package or ingredient, that have a brand or a
  model-cleaned name (an open `product.name` suggestion of origin `model`);
  receipts' own names are cut too short. Query: the brand (its own, else an
  open suggestion's) then the name, as tokens without sizes.
- **Search:** `{openfoodfacts_url}/cgi/search.pl` (`openfoodfacts::search`,
  10 hits), at most `maxSearches` (20) a run and one per
  `openfoodfacts_spacing` (7 s; their limit is 10 a minute). Each answer is
  kept by query in `openfoodfacts_searches` (v47) for `CACHE_DAYS` (30): a
  later run reads it without a call. A failed search fails the run.
- **Close hit** (`openfoodfacts::close`): every name word in the hit's name
  and brands, and every brand word in its brands; one per barcode. One close
  hit suggests (origin `openfoodfacts`, confidence 0.8, the hit as the
  reason) the barcode, brand and package the product lacks, and puts the
  hit's nutrition on the product's open `product.new_ingredient` as
  `draft` (an `IngredientDraft`). None or more than one: nothing.
- **Off:** `app_settings` `openfoodfacts_lookup` = `off`
  (`GET`/`PUT /suggestions/settings {openFoodFacts}`); the step then calls
  nothing (`stopped: off`).
- **Summary:** `searched`, `cached`, `suggested`, `drafts`, `notFound`,
  `ambiguous`, `left`.
- **Tests:** `src/openfoodfacts_fixtures/` holds a recorded search answer;
  the test config points `openfoodfacts_url` at nothing, so tests never
  reach the network.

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
| `product.new_ingredient` | `products` | `{value}` (its name; `draft`: Open Food Facts' nutrition, not part of what makes it the same suggestion) | `catalog::link` to the ingredient the desktop's form made (`{ingredientId}` in the accept body); `400` without it; stale once the product has an ingredient |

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
| `POST /suggestions/:id/accept {ingredientId?}` | `{suggestion, priced?}`; `ingredientId` only for a new ingredient (the one made) |
| `POST /suggestions/:id/reject` | `{suggestion}` |
| `POST /suggestions/decide {accept: [ids], reject: [ids]}` | each in its own transaction; `{accepted, rejected, refused: [{id, status, message}], priced}` |
| `GET`/`PUT /suggestions/settings {openFoodFacts}` | whether `lookup_openfoodfacts` searches |
