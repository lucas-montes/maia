import { api, type Ingredient, type ProductPrices } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { cheapestSince, DAY_MS, latestPrice, priceHistory } from "../lib/food";
import { basisWords, cheapestLine, latestLine, lineHistory } from "../lib/productPrices";
import { mountListPage } from "../ui/listPage";
import { listState } from "../ui/listState";
import { stateLabel } from "../ui/parts";
import { loadIngredients, loadStores, must, oneDecimal, whole } from "./foodData";
import { mountIngredient } from "./ingredient";

/** The store names, by id, for "Cheapest at". */
let stores = new Map<string, string>();

/** A row: an ingredient, or a food product no ingredient was chosen for. */
type Row = { ingredient: Ingredient; product?: undefined } | { product: ProductPrices; ingredient?: undefined };

/** The filter that shows products instead of ingredients, and its value. */
export const SHOW = "show";
export const PRODUCTS = "products";

const YEAR_MS = 365 * DAY_MS;
const QUARTER_MS = 90 * DAY_MS;
const WIDTH = 120;
const HEIGHT = 24;
const EDGE = 4;

/** Prices over the last 12 months, placed by date, the latest as a dot. */
function sparkline(points: { date: number; value: number }[], from: number, now: number): string {
  if (!points.length) return "";
  const values = points.map((p) => p.value);
  const low = Math.min(...values);
  const range = Math.max(...values) - low;
  const at = points.map((p) => [EDGE + ((p.date - from) / (now - from)) * (WIDTH - 2 * EDGE), range ? HEIGHT - EDGE - ((p.value - low) / range) * (HEIGHT - 2 * EDGE) : HEIGHT / 2]);
  const [x, y] = at[at.length - 1];
  return `<svg class="food-trend" width="${WIDTH}" height="${HEIGHT}" viewBox="0 0 ${WIDTH} ${HEIGHT}" aria-hidden="true"><polyline points="${at.map((p) => p.map((n) => n.toFixed(1)).join(",")).join(" ")}" /><circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="3" /></svg>`;
}

function trend(r: Row): string {
  const now = Date.now();
  const from = now - YEAR_MS;
  return sparkline(r.product ? lineHistory(r.product.prices, from) : priceHistory(r.ingredient.prices, from), from, now);
}

function latest(r: Row): string {
  if (r.product) {
    const p = latestLine(r.product.prices);
    if (!p) return `<span class="ui-note">–</span>`;
    return `${p.value.toFixed(2)} <span class="ui-note">${escapeHtml(p.currency)} / ${basisWords(p.basis)}</span>`;
  }
  const p = latestPrice(r.ingredient.prices);
  return p ? `${p.per100g.toFixed(2)} <span class="ui-note">${escapeHtml(p.currencyCode)} / 100 g</span>` : `<span class="ui-note">–</span>`;
}

/** What sorts the latest price: per 100 g, then per litre, then per item. */
function latestKey(r: Row): number | null {
  if (!r.product) return latestPrice(r.ingredient.prices)?.per100g ?? null;
  const p = latestLine(r.product.prices);
  return p ? p.value + (p.basis === "per100g" ? 0 : p.basis === "perLitre" ? 1e6 : 2e6) : null;
}

function cheapestStore(r: Row): string | null {
  const since = Date.now() - QUARTER_MS;
  if (r.product) return cheapestLine(r.product.prices, since) ? r.product.storeName || "A deleted store" : null;
  const p = cheapestSince(r.ingredient.prices, since);
  return p ? (stores.get(p.storeId) ?? "A deleted store") : null;
}

function cheapest(r: Row): string {
  const store = cheapestStore(r);
  if (store !== null) return `<span class="ui-note">${escapeHtml(store)}</span>`;
  const any = r.product ? r.product.prices.length > 0 : Boolean(latestPrice(r.ingredient.prices));
  return `<span class="ui-note">${any ? "Nothing in 3 months" : "No price yet"}</span>`;
}

function name(r: Row): string {
  if (r.product) {
    const p = r.product;
    const item = latestLine(p.prices)?.basis === "perItem" ? ` ${stateLabel("waiting", "Per item")}` : "";
    return `${escapeHtml(p.name)} <span class="ui-note">${escapeHtml([p.brand, p.storeName].filter(Boolean).join(" · "))}</span>${item}`;
  }
  const i = r.ingredient;
  return `${escapeHtml(i.name)}${i.brand ? ` <span class="ui-note">${escapeHtml(i.brand)}</span>` : ""}${i.is_archived ? ` ${stateLabel("waiting", "Archived")}` : ""}`;
}

const NONE = `<span class="ui-note">–</span>`;

/** A nutrient of an ingredient; a product has none of its own. */
const nutrient = (of: (i: Ingredient) => number | null | undefined, show: (n: number | null | undefined) => string) => ({
  sort: (r: Row) => (r.ingredient ? of(r.ingredient) : null),
  cell: (r: Row) => (r.ingredient ? show(of(r.ingredient)) : NONE),
});

const note = (s: string): string => `<span class="ui-note">${s}</span>`;

/** Ingredients: what each has per 100 g and what it costs, a page at a time;
 *  or the food products no ingredient was chosen for, and what they cost. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountIngredient(root, item);
  return mountListPage<Row>(root, {
    view: "ingredients",
    title: "Ingredients",
    noun: () => (showsProducts() ? ["product without an ingredient", "products without an ingredient"] : ["ingredient", "ingredients"]),
    id: (r) => (r.product ? `product:${r.product.id}` : r.ingredient.id),
    address: (r) => (r.product ? { view: "products", item: r.product.id } : { view: "ingredients", item: r.ingredient.id }),
    load: async () => {
      const [ingredients, list, products] = await Promise.all([
        loadIngredients(),
        loadStores().catch(() => []),
        api.listProductPrices().then((res) => must<ProductPrices[]>(res, "product prices")),
      ]);
      stores = new Map(list.map((s) => [s.id, s.name]));
      return [...ingredients.map((ingredient) => ({ ingredient })), ...products.map((product) => ({ product }))];
    },
    text: (r) => (r.product ? [r.product.name, r.product.brand ?? "", r.product.storeName] : [r.ingredient.name, r.ingredient.brand ?? "", r.ingredient.barcode ?? ""]).join(" "),
    columns: [
      { title: "Ingredient", sort: (r) => (r.product ? r.product.name : r.ingredient.name), cell: name },
      { title: "kcal", ...nutrient((i) => i.calories_per100g, (n) => whole(n ?? 0)), number: true },
      { title: "Protein", ...nutrient((i) => i.protein_per100g, (n) => note(oneDecimal(n))), number: true, hide: "narrow" },
      { title: "Carbs", ...nutrient((i) => i.carbs_per100g, (n) => note(oneDecimal(n))), number: true, hide: "medium" },
      { title: "Fat", ...nutrient((i) => i.fat_per100g, (n) => note(oneDecimal(n))), number: true, hide: "medium" },
      { title: "Latest", sort: latestKey, cell: latest, number: true },
      { title: "Price, 12 months", cell: trend, number: true, hide: "narrow" },
      { title: "Cheapest, 3 months", sort: cheapestStore, cell: cheapest, hide: "medium" },
    ],
    filters: [
      {
        name: SHOW,
        label: "Show",
        options: () => [
          ["ingredients", "Ingredients"],
          [PRODUCTS, "Products without an ingredient"],
        ],
        match: (r, value) => (value === PRODUCTS) === Boolean(r.product),
      },
      {
        name: "price",
        all: "With or without a price",
        options: () => [
          ["yes", "With a price"],
          ["no", "Without a price"],
        ],
        match: (r, value) => (value === "yes") === (r.product ? r.product.prices.length > 0 : Boolean(latestPrice(r.ingredient.prices))),
      },
      {
        name: "state",
        all: "In use and archived",
        options: () => [
          ["active", "In use"],
          ["archived", "Archived"],
        ],
        match: (r, value) => (value === "archived") === Boolean(r.ingredient?.is_archived),
      },
    ],
    initialFilters: { [SHOW]: "ingredients", state: "active" },
    countNote: (rows) => {
      if (showsProducts()) return "open one to choose its ingredient";
      const none = rows.filter((r) => r.ingredient && !r.ingredient.is_archived && !latestPrice(r.ingredient.prices)).length;
      return none ? `${none.toLocaleString()} without a price` : "";
    },
    empty: { title: "No ingredients yet", how: "Make one with New ingredient, or confirm a receipt that has new ones." },
    create: "New ingredient",
  });
}

/** Whether the list shows products rather than ingredients. */
function showsProducts(): boolean {
  return listState("ingredients").filters[SHOW] === PRODUCTS;
}

/** Sets the list to show the products without an ingredient, before going there. */
export function showProducts(): void {
  listState("ingredients").filters[SHOW] = PRODUCTS;
}
