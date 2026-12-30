# Receipts: products

A **product** is what a shop sells, as its receipts print it: food or not.
A product line of a read receipt whose store is known is a **sighting** of
one, once the store knows it or the user chose it. On the receipt page a line
is a product, never an ingredient. A product may be linked to an **ingredient** (food you eat, with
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

## Tables (v29; packages v45)

| Table | Holds |
|---|---|
| `products` | `store_id`, current `name`, `brand`, `barcode`, `category`, package (`package_amount` in `g` or `ml`, `package_unit`, `package_count`: "6 x 330 ml" is 1980 ml, 6); `ingredient_id` and `link_source` (auto, ai, manual); `ignored_at`; soft-deleted by a merge |
| `product_keys` | `(store_id, key)` → `product_id`: the normalised printed name (`matching/text.rs`) and `code:<code>`. Several printings of one product are several keys. Replaced `product_aliases` |
| `product_sightings` | `(receipt_id, line)` → product, with `printed`, `quantity`, `unit`, `unit_price`, `price`, `currency`, `seen_at` (noon on the receipt's day), and the line's package (same three columns; none for a weighed line). The product's own price history, priced or not |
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
  otherwise the store's keys find it, code first, then name; **else the line
  has no product** (it is open) until the user links or creates one (below);
- every key of the line is filed under its product, unless the store files that
  key elsewhere;
- a receipt without a store has no sightings; one whose store changed moves
  to the new store's products.
- a product without a package takes the one its sightings agree on
  (`catalog::fill_package`): a `receipt` fact, field `package`, valued as
  `Package` shows it ("160 g", "1.5 l", "6 x 330 ml"); sightings that
  disagree give none. v45 did this over the existing sightings.

A line's product is chosen on the receipt page (any receipt, confirmed too:
products are not locked by confirming), through `catalog::link_line`,
`create_for_line` and `unlink_line`:

| Route | Does |
|---|---|
| `PUT /receipt-pictures/:id/lines/:line/product {productId}` | the line is that product of the store: its keys move to it, and every line printed so at the store follows |
| `POST /receipt-pictures/:id/lines/:line/product {name, category}` | a new product of the store (`manual` name and category facts; the line's code as barcode when it is one), then as PUT |
| `DELETE /receipt-pictures/:id/lines/:line/product` | the store forgets the line's keys for that product; every line printed so is without a product again |

Each answers the receipt's page. A line without a product carries
`productCandidates`: the store's products whose name or brand shares words with
the printed name, a barcode equal to its code first (`catalog::candidates`,
best 5). Matching a line to an ingredient (the older `PUT …/lines/:line`, used
by Improve with AI) still makes the line's product when there is none.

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
| `PUT /products/:id` | `name`, `brand`, `barcode` (8–14 digits), `category`, `package` (text: "500 g", "1 l", "6x0,33L"; anything else `422`); absent stays, null clears; each change a `manual` fact; same value, no fact |
| `POST /products/:id/lookup {barcode?}` | Open Food Facts by the product's barcode or the one given; name, brand and barcode become `openfoodfacts` facts; answers the nutrition as `draft` |
| `PUT /products/:id/ingredient {ingredientId, source?}` | links it and prices every sighting not already matched or rejected for that ingredient, **confirmed receipts too**; each price is an effect of its receipt; answers `priced` |
| `DELETE /products/:id/ingredient` | unlinks it and undoes the prices its lines recorded as that ingredient, newest first (lines of one day share a price row), except edited ones |
| `POST /products/:id/ignore`, `/unignore` | not worth identifying |
| `POST /products/:id/merge {into}` | same store only: keys, sightings and facts move to `into`, which fills its empty values from the other; the other is soft-deleted; the moved lines are priced |

Every change answers the product's page. Rules: `src/matching/catalog.rs`;
handlers: `src/handlers/products.rs`.

## Open after confirming

A **line** is open while it has no product. A product is **open** (on the
Products page) when it is not ignored and has no category
(`catalog::OPEN_SQL`); one made from a receipt line always has one. Food and
drink need no ingredient: it is nice to know (nutrition is rarely known while
going through a receipt) and is linked or created later on the product page.

Confirming locks the reading, the store and the lines on the receipt, but not
its products: they are changed on `/products`, and linking one prices its lines
on confirmed receipts. `catalog::still_open` (the `transaction` and `lines`
[issues](reading.md#issues) of a confirmed receipt) lists each confirmed receipt that has no transaction (unless the
reading says `payment_method = cash`) or has sold lines without a product
(`lines`). Nothing about it is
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
- **Receipt page:** "What it is" is the line's product, linked to its page,
  with Change. A line without one shows the likely product as "X? Use", or a
  field (`ui/combobox.ts`) that searches the store's products (the likely ones
  before anything is typed) and ends with "Create product '<typed>'", which
  asks the name and category (`askNewProduct`). The rows come from
  `lib/lineProducts.ts`. Without a store the line says "Choose the shop first".
  "Settle N open lines" walks the lines without a product in a picker (Alt+N
  create, Alt+S skip). The opened line adds "Not this product" (unlink).
  A product linked to an ingredient names it beside the product (`LineProduct.ingredientName`,
  linked to its page). A food, drink or uncategorised product without one
  shows the line's likely ingredient as "Ingredient X? Use" when it shares at
  least half the printed words or the store learned it: the server picks it
  (`LineView.likely`, `products::likely`, `LIKELY_INGREDIENT` 0.5; below it
  the guess is a shared word, "filet" or "xxl"); Use is
  `PUT /products/:id/ingredient`, so it prices every line of the product,
  confirmed receipts too. Any other ingredient is chosen on the product page.
- **Receipt list:** confirmed receipts with something open read "Confirmed, 2
  lines without a product" or "Confirmed, 2 open" and are under the stage "Still
  open".

## Prices of products without an ingredient

`maia_read::product_prices::without_ingredient`: every food, drink or
not-yet-known product with no ingredient (not ignored or deleted) and a price
for each of its lines on live receipts, in a plain currency, oldest first. A
line is priced, in this order:

1. **Its own package** (g or ml): price over quantity × package, per 100 g
   or per litre.
2. **Weighed** in kg or l, or in g or ml from 10 up: per 100 g or per litre.
   Under 10 g or ml the quantity is a count the reading put in the size's unit.
3. **The product's package:** quantity × it.
4. Otherwise **per item**: price over quantity, which is compared with nothing.

The desktop shows them on Ingredients under Show "Products without an
ingredient" (latest price with its unit, 12-month trend and cheapest in 3
months, among lines of the latest's basis and currency); a row opens the
product, where Choose ingredient links it. Prices counts them, with a link
there.

## Known gaps

- Read receipts without a store have no products. On the live database at
  migration (2026-12-11), 202 of 243 read receipts had no store.
- The 142 products made automatically before 2026-12-14 (one per printing)
  still match their lines; they have no category until one is set or a suggested one
  accepted.
- Improve with AI proposes ingredients for lines, not products.
- A misread date puts a sighting far in the future (12 Spar products were "last
  seen" in 2607 and 2706), and the list's newest-first order shows them first.
- Open Food Facts is searched only for products with a brand or a model-cleaned name
  (`lookup_openfoodfacts`); anonymous searches can answer 503.
- A size printed right after a dot or letters ("POD.345 g", "VAN.400 g") is
  not found in the name: on the live database (2026-12-30) 4 such lines have
  no package and their quantity reads 1 g or 1 ml, so they are priced per item.
- Only the same barcode on a product linked at another store links one by itself;
  everything else is a suggestion. On the live database (2026-12-30) 1 of 450 food products
  has an ingredient and 5 lines are priced, so the price pages rely on products without one.

See also: [matching.md](matching.md), [reading.md](reading.md),
[context-map.md](../context-map.md)
