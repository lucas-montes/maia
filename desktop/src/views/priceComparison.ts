import { formatAddress } from "../lib/address";
import { api, type Ingredient, type ProductPrices } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { cheapestSince, DAY_MS } from "../lib/food";
import { mountListPage } from "../ui/listPage";
import { baseCurrency, loadIngredients, loadStores, must, oneDecimal } from "./foodData";
import { showProducts } from "./ingredients";

type Period = "week" | "month" | "year";

const PERIODS: [Period, string][] = [
  ["month", "This month"],
  ["week", "This week"],
  ["year", "This year"],
];

const NUTRIENTS = [
  ["protein", "Protein", (i: Ingredient) => i.protein_per100g],
  ["carbs", "Carbs", (i: Ingredient) => i.carbs_per100g],
  ["fat", "Fat", (i: Ingredient) => i.fat_per100g],
  ["fiber", "Fiber", (i: Ingredient) => i.fiber_per100g],
  ["sugar", "Sugar", (i: Ingredient) => i.sugar_per100g],
  ["sodium", "Sodium", (i: Ingredient) => i.sodium_per100g],
] as const;

/** One ingredient in the ranking of one nutrient in one period. */
interface Row {
  key: string;
  period: Period;
  nutrient: string;
  ingredient: Ingredient;
  /** Grams of the nutrient in 100 g. */
  amount: number;
  /** What 100 g of the ingredient cost in the period. */
  per100g: number;
  /** What 100 g of the nutrient cost through this ingredient. */
  perNutrient: number;
  rank: number;
  /** Width of the bar, as a share of the longest drawn. */
  bar: number;
  cheapestAt: string;
}

let currency = "EUR";

async function load(): Promise<Row[]> {
  const now = Date.now();
  const [ingredients, stores, base, ...periods] = await Promise.all([
    loadIngredients(),
    loadStores().catch(() => []),
    baseCurrency(),
    ...PERIODS.map(([period]) => api.periodPrices({ period, atMs: now })),
  ]);
  currency = base;
  const names = new Map(stores.map((s) => [s.id, s.name]));
  const byId = new Map(ingredients.map((i) => [i.id, i]));
  const rows: Row[] = [];
  PERIODS.forEach(([period], at) => {
    const prices = must<{ ingredientId: string; pricePer100g: number }[]>(periods[at], "prices");
    for (const [nutrient, , amountOf] of NUTRIENTS) {
      const ranked = prices
        .map((p) => ({ p, ingredient: byId.get(p.ingredientId), amount: 0 }))
        .map((x) => ({ ...x, amount: x.ingredient ? (amountOf(x.ingredient) ?? 0) : 0 }))
        .filter((x): x is { p: (typeof prices)[number]; ingredient: Ingredient; amount: number } => Boolean(x.ingredient) && x.amount > 0)
        .map((x) => ({ ...x, perNutrient: (x.p.pricePer100g / x.amount) * 100 }))
        .sort((a, b) => a.perNutrient - b.perNutrient);
      // The longest bar is the dearest but a tenth, so a few very dear ones do
      // not flatten all the others.
      const longest = ranked.length ? ranked[Math.max(0, Math.ceil(ranked.length * 0.9) - 1)].perNutrient : 1;
      ranked.forEach((x, i) => {
        const cheap = cheapestSince(x.ingredient.prices, now - 90 * DAY_MS);
        rows.push({
          key: `${period}:${nutrient}:${x.ingredient.id}`,
          period,
          nutrient,
          ingredient: x.ingredient,
          amount: x.amount,
          per100g: x.p.pricePer100g,
          perNutrient: x.perNutrient,
          rank: i + 1,
          bar: Math.min(1, x.perNutrient / longest),
          cheapestAt: cheap ? (names.get(cheap.storeId) ?? "") : "",
        });
      });
    }
  });
  return rows;
}

/** How many food products have prices but no ingredient, so are not ranked here, with a link to them. */
const unlinked = {
  html: (): string => `<p class="ui-note" data-slot="unlinked"></p>`,
  mount: (element: HTMLElement): void => {
    void api
      .listProductPrices()
      .then((res) => {
        const n = must<ProductPrices[]>(res, "product prices").length;
        const p = element.querySelector<HTMLElement>("[data-slot='unlinked']");
        if (!p || n === 0) return;
        p.innerHTML = `${n.toLocaleString()} ${n === 1 ? "product has" : "products have"} prices but no ingredient, so ${n === 1 ? "it is" : "they are"} not ranked here. <a class="ui-link" href="${escapeHtml(formatAddress({ view: "ingredients", item: null }))}" data-slot="products">See them</a>`;
        p.querySelector("[data-slot='products']")?.addEventListener("click", showProducts);
      })
      .catch(() => undefined);
  },
};

const money = (n: number): string => (n < 10 ? n.toFixed(2) : n.toFixed(1));

/** Prices: which ingredients give a nutrient for the least money, in a week,
 *  month or year, from what was paid and what was eaten. */
export function mount(root: HTMLElement): () => void {
  return mountListPage<Row>(root, {
    view: "priceComparison",
    title: "Prices",
    noun: ["ingredient", "ingredients"],
    id: (r) => r.key,
    load,
    text: (r) => [r.ingredient.name, r.ingredient.brand ?? ""].join(" "),
    columns: [
      { title: "#", sort: (r) => r.rank, cell: (r) => `<span class="ui-note">${r.rank}</span>`, number: true },
      { title: "Ingredient", sort: (r) => r.ingredient.name, cell: (r) => `<a href="${escapeHtml(formatAddress({ view: "ingredients", item: r.ingredient.id }))}">${escapeHtml(r.ingredient.name)}</a>` },
      {
        title: "Per 100 g of the nutrient",
        sort: (r) => r.perNutrient,
        cell: (r) => `<span class="food-bar"><i style="width: ${Math.max(2, r.bar * 100).toFixed(1)}%"${r.rank > 3 ? ` class="food-bar-quiet"` : ""}></i><span>${money(r.perNutrient)}</span></span>`,
      },
      { title: "In 100 g", sort: (r) => r.amount, cell: (r) => `<span class="ui-note">${oneDecimal(r.amount)} g</span>`, number: true, hide: "narrow" },
      { title: "Per 100 g", sort: (r) => r.per100g, cell: (r) => `<span class="ui-note">${r.per100g.toFixed(2)}</span>`, number: true, hide: "narrow" },
      { title: "Cheapest, 3 months", sort: (r) => r.cheapestAt || null, cell: (r) => `<span class="ui-note">${escapeHtml(r.cheapestAt || "–")}</span>`, hide: "medium" },
    ],
    filters: [
      { name: "nutrient", label: "Nutrient", options: () => NUTRIENTS.map(([value, words]) => [value, words]), match: (r, value) => r.nutrient === value },
      { name: "period", label: "Period", options: () => PERIODS, match: (r, value) => r.period === value },
    ],
    initialFilters: { nutrient: "protein", period: "month" },
    countNote: () => `prices in ${currency}`,
    above: unlinked,
    opens: false,
    note: "Prices are added on an ingredient's page",
    empty: {
      title: "No prices to compare yet",
      how: "A price here is what was paid for an ingredient over what of it was eaten in the period. Add prices on an ingredient's page, or confirm receipts.",
    },
    create: null,
  });
}
