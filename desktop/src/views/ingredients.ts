import type { Ingredient } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { cheapestSince, DAY_MS, latestPrice, priceHistory } from "../lib/food";
import { mountListPage } from "../ui/listPage";
import { stateLabel } from "../ui/parts";
import { loadIngredients, loadStores, oneDecimal, whole } from "./foodData";
import { mountIngredient } from "./ingredient";

/** The store names, by id, for "Cheapest at". */
let stores = new Map<string, string>();

const YEAR_MS = 365 * DAY_MS;
const WIDTH = 120;
const HEIGHT = 24;
const EDGE = 4;

/** The price per 100 g over the last 12 months, placed by date, the latest as a dot. */
function trend(i: Ingredient): string {
  const now = Date.now();
  const from = now - YEAR_MS;
  const points = priceHistory(i.prices, from);
  if (!points.length) return "";
  const values = points.map((p) => p.value);
  const low = Math.min(...values);
  const range = Math.max(...values) - low;
  const at = points.map((p) => [EDGE + ((p.date - from) / (now - from)) * (WIDTH - 2 * EDGE), range ? HEIGHT - EDGE - ((p.value - low) / range) * (HEIGHT - 2 * EDGE) : HEIGHT / 2]);
  const [x, y] = at[at.length - 1];
  return `<svg class="food-trend" width="${WIDTH}" height="${HEIGHT}" viewBox="0 0 ${WIDTH} ${HEIGHT}" aria-hidden="true"><polyline points="${at.map((p) => p.map((n) => n.toFixed(1)).join(",")).join(" ")}" /><circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="3" /></svg>`;
}

function latest(i: Ingredient): string {
  const p = latestPrice(i.prices);
  return p ? `${p.per100g.toFixed(2)} <span class="ui-note">${escapeHtml(p.currencyCode)}</span>` : `<span class="ui-note">–</span>`;
}

function cheapest(i: Ingredient): string {
  const p = cheapestSince(i.prices, Date.now() - 90 * DAY_MS);
  if (!p) return `<span class="ui-note">${latestPrice(i.prices) ? "Nothing in 3 months" : "No price yet"}</span>`;
  return `<span class="ui-note">${escapeHtml(stores.get(p.storeId) ?? "A deleted store")}</span>`;
}

/** Ingredients: what each has per 100 g and what it costs, a page at a time. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountIngredient(root, item);
  return mountListPage<Ingredient>(root, {
    view: "ingredients",
    title: "Ingredients",
    noun: ["ingredient", "ingredients"],
    id: (i) => i.id,
    load: async () => {
      const [rows, list] = await Promise.all([loadIngredients(), loadStores().catch(() => [])]);
      stores = new Map(list.map((s) => [s.id, s.name]));
      return rows;
    },
    text: (i) => [i.name, i.brand ?? "", i.barcode ?? ""].join(" "),
    columns: [
      { title: "Ingredient", sort: (i) => i.name, cell: (i) => `${escapeHtml(i.name)}${i.brand ? ` <span class="ui-note">${escapeHtml(i.brand)}</span>` : ""}${i.is_archived ? ` ${stateLabel("waiting", "Archived")}` : ""}` },
      { title: "kcal", sort: (i) => i.calories_per100g, cell: (i) => whole(i.calories_per100g), number: true },
      { title: "Protein", sort: (i) => i.protein_per100g, cell: (i) => `<span class="ui-note">${oneDecimal(i.protein_per100g)}</span>`, number: true, hide: "narrow" },
      { title: "Carbs", sort: (i) => i.carbs_per100g, cell: (i) => `<span class="ui-note">${oneDecimal(i.carbs_per100g)}</span>`, number: true, hide: "medium" },
      { title: "Fat", sort: (i) => i.fat_per100g, cell: (i) => `<span class="ui-note">${oneDecimal(i.fat_per100g)}</span>`, number: true, hide: "medium" },
      { title: "Latest / 100 g", sort: (i) => latestPrice(i.prices)?.per100g, cell: latest, number: true },
      { title: "Price, 12 months", cell: trend, number: true, hide: "narrow" },
      { title: "Cheapest, 3 months", sort: (i) => { const p = cheapestSince(i.prices, Date.now() - 90 * DAY_MS); return p ? (stores.get(p.storeId) ?? "") : null; }, cell: cheapest, hide: "medium" },
    ],
    filters: [
      {
        name: "price",
        all: "With or without a price",
        options: () => [
          ["yes", "With a price"],
          ["no", "Without a price"],
        ],
        match: (i, value) => (value === "yes") === Boolean(latestPrice(i.prices)),
      },
      {
        name: "state",
        all: "In use and archived",
        options: () => [
          ["active", "In use"],
          ["archived", "Archived"],
        ],
        match: (i, value) => (value === "archived") === i.is_archived,
      },
    ],
    initialFilters: { state: "active" },
    countNote: (rows) => {
      const none = rows.filter((i) => !i.is_archived && !latestPrice(i.prices)).length;
      return none ? `${none.toLocaleString()} without a price` : "";
    },
    empty: { title: "No ingredients yet", how: "Make one with New ingredient, or confirm a receipt that has new ones." },
    create: "New ingredient",
  });
}
