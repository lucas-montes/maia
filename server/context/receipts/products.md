# Receipts: products

A **product** is what a shop sells, as its receipts print it: food or not.
Every product line of a read receipt whose store is known is a **sighting** of
one. A product may be linked to an **ingredient** (food you eat, with
nutrition); a line whose product has one is priced as it
([matching.md](matching.md#lines)). Products are server-only and never synced
to the phone.

```mermaid
erDiagram
  receipts ||--o{ product_sightings : "each product line"
  products ||--o{ product_sightings : "seen as"
  products ||--o{ product_keys : "printed as / code"
  products ||--o{ product_facts : "every value, with its origin"
  products }o--o| ingredients : "optionally is"
  stores ||--o{ products : sells
```

## Tables (v29)

| Table | Holds |
|---|---|
| `products` | `store_id`, current `name`, `brand`, `barcode`, `category`, `package_grams`; `ingredient_id` and `link_source` (auto, ai, manual); `ignored_at`; soft-deleted by a merge |
| `product_keys` | `(store_id, key)` → `product_id`: the normalised printed name (`matching/text.rs`) and `code:<code>`. Several printings of one product are several keys. Replaced `product_aliases` |
| `product_sightings` | `(receipt_id, line)` → product, with `printed`, `quantity`, `unit`, `unit_price`, `price`, `currency`, `seen_at` (noon on the receipt's day). The product's own price history, priced or not |
| `product_facts` | every value a field was ever given: `field`, `value`, `source`, `reference`, `created_at` |

**Per store:** the same thing at two shops is two products; the barcode and the
ingredient link them. **Categories** are a fixed list in
`catalog::CATEGORIES`: food, drink, household, hygiene, other.

## Where a product came from

Three answers:
- **Sightings:** which receipts and lines, on which days, at which prices.
- **Facts:** who said each value. `source` is `receipt` (reference: the
  receipt id), `manual`, `openfoodfacts` (reference: the product's URL) or `ai`
  (reference: the model). The value on `products` is the latest one kept.
  Linking a product without a category makes it food, as a fact from the
  link's source with reference `ingredient <id>`. A merge adds a `merged` fact.
- **Keys:** how the shop prints it.

## How sightings are made

`catalog::sight` runs whenever the rules run on a receipt (`products::resolve`:
after a read, a correction, a store choice, `match`), and before a line is
matched. It is idempotent and derived, so sightings are not receipt effects:
- each `kind = product` line gets one sighting; deposits, bags and fees none;
- the same printing on the same line stays on its product (even after a merge);
  otherwise the store's keys find it, code first, then name; else a new product
  is made, named and coded as printed (a code of 8, 12, 13 or 14 digits is its
  barcode), with `receipt` facts;
- every key of the line is filed under its product, unless the store files that
  key elsewhere;
- a receipt without a store has no sightings; one whose store changed moves
  to the new store's products.

A product left with no sighting, no ingredient, not ignored and with no fact
other than `receipt` is removed (`catalog::prune`). Deleting a receipt or
undoing the store it created forgets its sightings. Confirmed receipts keep
theirs: the rules skip them.

The migration (v29) made each learned name a product linked to its ingredient
(a code learned from the same receipt for the same ingredient joined it), saw
every read receipt with a store, relabelled old `product_alias_learned` effects
to `target_table = product_keys`, and dropped `product_aliases`.

## Enrichment (manual)

Nothing runs by itself.

| Route | Does |
|---|---|
| `GET /products` | every live product of a live store with its ingredient, `open`, `seen`, last price and day; and the categories |
| `GET /products/:id` | the product, its facts (newest first), sightings (with `confirmed` and the ingredient each line is priced as), keys |
| `PUT /products/:id` | `name`, `brand`, `barcode` (8–14 digits), `category`, `packageGrams`; absent stays, null clears; each change a `manual` fact; same value, no fact |
| `POST /products/:id/lookup {barcode?}` | Open Food Facts by the product's barcode or the one given; name, brand and barcode become `openfoodfacts` facts; answers the nutrition as `draft` |
| `PUT /products/:id/ingredient {ingredientId, source?}` | links it and prices every sighting not already matched or rejected for that ingredient, **confirmed receipts too**; each price is an effect of its receipt; answers `priced` |
| `DELETE /products/:id/ingredient` | unlinks it and undoes the prices its lines recorded as that ingredient, newest first (lines of one day share a price row), except edited ones |
| `POST /products/:id/ignore`, `/unignore` | not worth identifying |
| `POST /products/:id/merge {into}` | same store only: keys, sightings and facts move to `into`, which fills its empty values from the other; the other is soft-deleted; the moved lines are priced |

Every change answers the product's page. Rules: `src/matching/catalog.rs`;
handlers: `src/handlers/products.rs`.

## Open after confirming

A product is **open** when it is not ignored and has no category
(`catalog::OPEN_SQL`). Food and drink without an ingredient are settled: the
ingredient is nice to know (nutrition is rarely known while going through a
receipt) and is linked or created later on the product page.

Confirming locks the reading, the store and the lines on the receipt, but not
its products: they are changed on `/products`, and linking one prices its lines
on confirmed receipts. `catalog::still_open` (in `GET /receipt-pictures/progress`
as `stillOpen`) lists each confirmed receipt that has no transaction (unless the
reading says `payment_method = cash`) or has open products. Nothing about it is
stored: it is derived on read.

## The desktop

- **Products** (`views/products.ts`, Food group): paged list, opens on "Needs
  you"; filters by state (needs you, could know more, complete, linked,
  ignored), shop, category and what is missing. A **Missing** column
  (`productMissing` in `lib/products.ts`) says what it lacks: needed first (a
  category), then nice to know (an ingredient, brand, barcode and package size
  for food and drink; brand and barcode for the rest). Products hold no nutrition; an
  ingredient is only ever made by hand.
- **Product page** (`views/product.ts`): state and buttons on top (see
  [matching.md](matching.md#buttons)), the product's values, "Printed as", the
  lines it was seen on (linking to their receipts) and "Where each value came
  from". Wording in `lib/products.ts`.
- **Receipt page:** each line names its product after the printed name ("needs
  a category" or "product") and links to it. A line whose product has a
  category is settled: "Food, no ingredient yet" or "Household, not food"
  (a likely ingredient is still offered for food). "It is…" on a line (Food,
  Drink, Household, Hygiene, Other) sets the product's category in one click
  (`PUT /products/:id`). A new ingredient is made only on the product page.
- **Receipt list:** confirmed receipts with something open read "Confirmed, 2
  products to identify" or "Confirmed, 2 open" and are under the stage "Still
  open".

## Known gaps

- Read receipts without a store have no products. On the live database at
  migration (2026-12-11), 202 of 243 read receipts had no store.
- A misread date puts a sighting far in the future (12 Spar products were "last
  seen" in 2607 and 2706), and the list's newest-first order shows them first.
- Open Food Facts is only asked by barcode; receipts rarely print one.
- No AI enrichment yet (`source = ai` is reserved).

See also: [matching.md](matching.md), [reading.md](reading.md),
[context-map.md](../context-map.md)
