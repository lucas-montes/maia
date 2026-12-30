import { formatAddress } from "../lib/address";
import { api, type ProductRow } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { categoryWords, MISSING_WORDS, productMissing, productState } from "../lib/products";
import { mountListPage } from "../ui/listPage";
import { stateLabel } from "../ui/parts";
import { must, shortDate } from "./foodData";
import { mountProduct } from "./product";
import { call } from "../ui/history";
import type { SuggestionCounts } from "../lib/suggestions";

/** Above the list: how many suggestions about products wait, linked to them. */
const suggested = {
  html: (): string => `<p class="ui-note" data-slot="suggested"></p>`,
  mount: (element: HTMLElement): void => {
    void call<SuggestionCounts>("get_suggestion_counts")
      .then((c) => {
        const n = c.open.products;
        const p = element.querySelector<HTMLElement>("[data-slot='suggested']");
        if (p && n > 0)
          p.innerHTML = `${n.toLocaleString()} ${n === 1 ? "suggestion" : "suggestions"} about products waiting. <a class="ui-link" href="${escapeHtml(formatAddress({ view: "suggestions", item: null }))}">Decide</a>`;
      })
      .catch(() => undefined);
  },
};

export async function loadProducts(): Promise<{ products: ProductRow[]; categories: string[] }> {
  return must<{ products: ProductRow[]; categories: string[] }>(await api.matchingRequest("GET", "/products"), "products");
}

const STATES: [value: string, words: string, match: (p: ProductRow) => boolean][] = [
  ["open", "Needs you", (p) => p.open],
  ["more", "Could know more", (p) => !p.open && productMissing(p).length > 0],
  ["complete", "Complete", (p) => !p.ignored && productMissing(p).length === 0],
  ["linked", "Linked to an ingredient", (p) => p.ingredientId !== null],
  ["ignored", "Ignored", (p) => p.ignored],
];

/** What it lacks: what is needed first, in the warning color, then what would be nice to know. */
function missingCell(p: ProductRow): string {
  const m = productMissing(p);
  if (p.ignored) return `<span class="ui-note">–</span>`;
  if (!m.length) return `<span class="ui-state-done">nothing</span>`;
  const needed = m.filter((x) => x.needed).map((x) => x.words);
  const nice = m.filter((x) => !x.needed).map((x) => x.words);
  return [needed.length ? `<span class="ui-state-waiting">${escapeHtml(needed.join(", "))}</span>` : "", nice.length ? `<span class="ui-note">${escapeHtml(nice.join(", "))}</span>` : ""].filter(Boolean).join(" · ");
}

/** Products: what shops sell, as their receipts print it, a page at a time.
 *  Opens on the ones that still need a category. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountProduct(root, item);
  return mountListPage<ProductRow>(root, {
    view: "products",
    title: "Products",
    noun: ["product", "products"],
    id: (p) => p.id,
    load: async () => (await loadProducts()).products,
    text: (p) => [p.name, p.brand, p.barcode, p.storeName, p.ingredientName].filter(Boolean).join(" "),
    columns: [
      { title: "Product", sort: (p) => p.name, cell: (p) => `${escapeHtml(p.name)}${p.brand ? ` <span class="ui-note">${escapeHtml(p.brand)}</span>` : ""}` },
      { title: "Shop", sort: (p) => p.storeName, cell: (p) => `<span class="ui-note">${escapeHtml(p.storeName)}</span>`, hide: "narrow" },
      { title: "Category", sort: (p) => p.category, cell: (p) => `<span class="ui-note">${escapeHtml(categoryWords(p.category))}</span>`, hide: "medium" },
      {
        title: "Status",
        sort: (p) => productState(p).words,
        cell: (p) => {
          const s = productState(p);
          return stateLabel(s.state, s.words);
        },
      },
      { title: "Missing", sort: (p) => productMissing(p).reduce((n, m) => n + (m.needed ? 10 : 1), 0), cell: missingCell, hide: "narrow" },
      { title: "Seen", sort: (p) => p.seen, cell: (p) => p.seen.toLocaleString(), number: true },
      {
        title: "Last price",
        sort: (p) => p.lastPrice,
        cell: (p) => (p.lastPrice === null ? "–" : `${p.lastPrice.toFixed(2)} <span class="ui-note">${escapeHtml(p.currency ?? "")}</span>`),
        number: true,
        hide: "narrow",
      },
      { title: "Last seen", sort: (p) => p.lastSeenAt, cell: (p) => `<span class="ui-note">${p.lastSeenAt ? escapeHtml(shortDate(p.lastSeenAt)) : "–"}</span>`, number: true, hide: "medium" },
    ],
    filters: [
      { name: "state", all: "Every product", options: () => STATES.map(([v, w]) => [v, w]), match: (p, v) => STATES.find(([s]) => s === v)?.[2](p) ?? true },
      {
        name: "store",
        all: "All shops",
        options: (rows) => [...new Map(rows.map((p) => [p.storeId, p.storeName])).entries()].sort((a, b) => a[1].localeCompare(b[1])),
        match: (p, v) => p.storeId === v,
      },
      {
        name: "missing",
        all: "Missing: any",
        options: () => MISSING_WORDS.map(([key, words]): [string, string] => [key, `Missing: ${words}`]),
        match: (p, v) => productMissing(p).some((m) => m.key === v),
      },
      {
        name: "category",
        all: "All categories",
        options: (rows) => [...new Set(rows.map((p) => p.category ?? ""))].sort().map((c) => [c || "none", c ? categoryWords(c) : "No category"]),
        match: (p, v) => (p.category ?? "none") === v,
      },
    ],
    above: suggested,
    initialFilters: { state: "open" },
    empty: { title: "No products yet", how: "Every line of a receipt whose shop is known becomes one." },
    create: null,
    note: "Made from receipts",
  });
}
