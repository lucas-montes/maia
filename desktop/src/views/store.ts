import { formatAddress } from "../lib/address";
import { api, type Ingredient, type Receipt, type ReceiptEffect, type StoreDetails } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { cheapestSince, DAY_MS, latestPrice } from "../lib/food";
import { readReading } from "../lib/receiptReading";
import type { Field, Values } from "../ui/form";
import { mountItemPage } from "../ui/itemPage";
import { pageOf } from "../ui/listState";
import { pagerHtml, wirePager } from "../ui/pager";
import { facts, section, stateLabel } from "../ui/parts";
import { showSort, sortButton, sortRows, wireSort, wireTableSorts, type SortKey } from "../ui/sort";
import { figures, loadIngredients, loadStores, must, shortDate, type StoreRow } from "./foodData";
import { loadReceipts, receiptDate } from "./stores";

/** What identifies a store, in the order the form shows it. */
const DETAILS: [keyof StoreDetails, string, string?][] = [
  ["brand", "Brand"],
  ["legalName", "Legal name"],
  ["country", "Country", "Two letters, such as HR"],
  ["taxId", "Tax number", "OIB, SIRET and the like"],
  ["taxIdKind", "Kind of tax number", "Such as OIB"],
  ["vatNumber", "VAT number"],
  ["address", "Address"],
  ["postcode", "Postcode"],
  ["city", "City"],
  ["website", "Website"],
];

interface Page {
  store: StoreRow;
  others: StoreRow[];
  receipts: Receipt[];
  ingredients: Ingredient[];
  /** The receipts that set or changed what identifies it. */
  origins: string[];
}

const RECEIPTS_PAGE = 10;

const total = (r: Receipt): { amount: number; currency: string } | null => {
  const reading = readReading(r.parsedJson);
  return reading?.total !== null && reading?.total !== undefined ? { amount: reading.total, currency: reading.currency ?? "" } : null;
};

/** The receipts table's order, kept while the app runs; newest first when none. */
let receiptsSort = "";
const RECEIPT_SORTS: ((r: Receipt) => SortKey)[] = [receiptDate, (r) => total(r)?.amount, (r) => readReading(r.parsedJson)?.items.length, (r) => (r.confirmedAt ? 1 : 0)];

function receiptsTable(p: Page, page: number): string {
  const sorted = sortRows(
    [...p.receipts].sort((a, b) => receiptDate(b) - receiptDate(a)),
    receiptsSort,
    (column) => RECEIPT_SORTS[Number(column)],
  );
  const shown = pageOf(sorted, page, RECEIPTS_PAGE);
  if (!sorted.length) return `<p class="ui-note">No receipts from this store yet.</p>`;
  return `<table class="ui-table">
      <thead><tr><th scope="col">${sortButton("0", "Date")}</th><th scope="col" class="ui-number">${sortButton("1", "Total")}</th><th scope="col" class="ui-number ui-hide-narrow">${sortButton("2", "Lines")}</th><th scope="col">${sortButton("3", "State")}</th></tr></thead>
      <tbody>${shown.shown
        .map((r) => {
          const t = total(r);
          const lines = readReading(r.parsedJson)?.items.length ?? null;
          return `<tr><td><a href="${escapeHtml(formatAddress({ view: "receipts", item: r.id }))}">${escapeHtml(shortDate(receiptDate(r)))}</a></td>
            <td class="ui-number">${t ? `${t.amount.toFixed(2)} <span class="ui-note">${escapeHtml(t.currency)}</span>` : "–"}</td>
            <td class="ui-number ui-hide-narrow"><span class="ui-note">${lines ?? "–"}</span></td>
            <td>${r.confirmedAt ? stateLabel("done", "Confirmed") : stateLabel("waiting", "To check")}</td></tr>`;
        })
        .join("")}</tbody>
    </table>
    <div data-slot="receipts-pager">${pagerHtml(shown.page, shown.pages, sorted.length, RECEIPTS_PAGE)}</div>`;
}

/** Each ingredient's latest price here, and a cheaper one elsewhere in 3 months. */
function pricesHere(p: Page): string {
  const since = Date.now() - 90 * DAY_MS;
  const names = new Map(p.others.map((s) => [s.id, s.name]));
  const rows = p.ingredients
    .map((i) => ({ i, here: latestPrice(i.prices.filter((x) => x.storeId === p.store.id)) }))
    .filter((x): x is { i: Ingredient; here: NonNullable<ReturnType<typeof latestPrice>> } => x.here !== null)
    .sort((a, b) => b.here.recordedAt - a.here.recordedAt)
    .slice(0, 12);
  if (!rows.length) return `<p class="ui-note">No prices with a package weight from this store yet.</p>`;
  return `<table class="ui-table" data-sorts="store-prices">
      <thead><tr><th scope="col">${sortButton("0", "Ingredient")}</th><th scope="col" class="ui-number">${sortButton("1", "Here, per 100 g")}</th><th scope="col" class="ui-number ui-hide-narrow">${sortButton("2", "Date")}</th><th scope="col">${sortButton("3", "Cheaper elsewhere")}</th></tr></thead>
      <tbody>${rows
        .map(({ i, here }) => {
          const best = cheapestSince(i.prices, since);
          const cheaper = best && best.storeId !== p.store.id && best.currencyCode === here.currencyCode && best.per100g < here.per100g - 0.005;
          return `<tr><td><a href="${escapeHtml(formatAddress({ view: "ingredients", item: i.id }))}">${escapeHtml(i.name)}</a></td>
            <td class="ui-number" data-v="${here.per100g}">${here.per100g.toFixed(2)} <span class="ui-note">${escapeHtml(here.currencyCode)}</span></td>
            <td class="ui-number ui-hide-narrow" data-v="${here.recordedAt}"><span class="ui-note">${escapeHtml(shortDate(here.recordedAt))}</span></td>
            <td data-v="${cheaper ? escapeHtml(names.get(best.storeId) ?? "Another store") : ""}">${cheaper ? `${escapeHtml(names.get(best.storeId) ?? "Another store")}, ${best.per100g.toFixed(2)}` : `<span class="ui-note">Cheapest here</span>`}</td></tr>`;
        })
        .join("")}</tbody>
    </table>
    <p class="ui-note">The latest ${rows.length === 12 ? "12 " : ""}ingredients priced here.</p>`;
}

function details(p: Page): string {
  const s = p.store;
  const yearAgo = Date.now() - 365 * DAY_MS;
  // Only one currency is added up; a store abroad is in its own.
  const totals = p.receipts.filter((r) => receiptDate(r) >= yearAgo).map(total).filter((t): t is { amount: number; currency: string } => t !== null);
  const currency = totals[0]?.currency ?? "";
  const spent = totals.filter((t) => t.currency === currency).reduce((sum, t) => sum + t.amount, 0);
  const tax = s.taxId ? `${s.taxId}${s.taxIdKind ? ` (${s.taxIdKind})` : ""}` : null;
  const origin = s.detailsSource ? `Filled in by ${s.detailsSource === "manual" ? "hand" : s.detailsSource === "ai" ? "the AI" : "a receipt"}.` : "";
  return `<div class="food-page">
    <div class="food-two">
      <section class="food-about" aria-label="What identifies the store">
        ${section("Store", [s.brand, s.legalName, s.country, tax, s.vatNumber].some(Boolean) ? facts([["Brand", s.brand], ["Legal name", s.legalName], ["Country", s.country], ["Tax number", tax], ["VAT number", s.vatNumber]]) : `<p class="ui-note">Nothing identifies it yet. Press Edit, or confirm a receipt from it.</p>`)}
        ${s.address || s.postcode || s.city || s.website ? section("Where", facts([["Address", s.address], ["Postcode", s.postcode], ["City", s.city], ["Website", s.website]])) : ""}
        ${
          origin || p.origins.length
            ? `<p class="ui-note">${escapeHtml(origin)}${p.origins.length ? ` Set or changed by ${p.origins.map((id, n) => `<a class="ui-link" href="${escapeHtml(formatAddress({ view: "receipts", item: id }))}">receipt ${n + 1}</a>`).join(", ")}.` : ""}</p>`
            : ""
        }
      </section>
      <div class="food-rest">
        ${figures([
          ["Receipts", s.receiptCount.toLocaleString()],
          ["Spent in 12 months", totals.length ? spent.toFixed(2) : "–", totals.length ? currency : ""],
          ["Prices recorded", s.priceCount.toLocaleString()],
        ])}
        <div class="food-cols">
          ${section("Receipts", `<div data-slot="receipts">${receiptsTable(p, 0)}</div>`)}
          ${section("Latest prices here", pricesHere(p))}
        </div>
      </div>
    </div></div>`;
}

function fields(p: Page | null): Field[] {
  return [
    { name: "name", label: "Name", value: p?.store.name ?? "", required: true },
    ...DETAILS.map(([key, label, hint]): Field => ({ name: key, label, value: (p?.store[key] as string | null) ?? "", hint })),
  ];
}

async function save(v: Values, p: Page | null): Promise<string> {
  const name = String(v.name);
  let id = p?.store.id;
  if (!id) id = must<{ id: string }>(await api.createStore({ name }), "store").id;
  else if (name !== p!.store.name) must(await api.matchingRequest("PUT", `/stores/${encodeURIComponent(id)}/name`, { name }), "answer");
  // Only what changed is sent, so a detail the user did not touch keeps where
  // it came from.
  const changed: Record<string, string> = {};
  for (const [key] of DETAILS) {
    const now = (v[key] as string | null) ?? "";
    if (now !== ((p?.store[key] as string | null) ?? "")) changed[key] = now;
  }
  if (Object.keys(changed).length) must(await api.matchingRequest("PUT", `/stores/${encodeURIComponent(id)}/details`, changed), "answer");
  return id;
}

/** One store: what identifies it beside its receipts and its latest prices. */
export function mountStore(root: HTMLElement, id: string): () => void {
  return mountItemPage<Page>(root, id, {
    view: "stores",
    list: "Stores",
    noun: "store",
    load: async (wanted) => {
      const [stores, receipts, ingredients, effects] = await Promise.all([
        loadStores(),
        loadReceipts().catch(() => []),
        loadIngredients().catch(() => []),
        api
          .matchingRequest<{ effects: ReceiptEffect[] }>("GET", `/receipt-effects?table=stores&id=${encodeURIComponent(wanted)}`)
          .then((r) => (r.success && r.data ? r.data.effects : []))
          .catch(() => []),
      ]);
      const store = stores.find((s) => s.id === wanted);
      if (!store) return null;
      return {
        store,
        others: stores,
        receipts: receipts.filter((r) => r.storeId === wanted),
        ingredients,
        origins: [...new Set(effects.map((e) => e.receiptId))],
      };
    },
    title: (p) => (p.store.city && !p.store.name.includes(p.store.city) ? `${p.store.name}, ${p.store.city}` : p.store.name),
    history: () => ({ table: "stores", id }),
    details,
    onDetails: (element, p) => {
      const slot = element.querySelector<HTMLElement>("[data-slot='receipts']");
      const draw = (to: number): void => {
        if (!slot) return;
        slot.innerHTML = receiptsTable(p, to);
        showSort(slot, receiptsSort);
      };
      if (slot)
        wireSort(
          slot,
          () => receiptsSort,
          (sort) => {
            receiptsSort = sort;
            draw(0);
          },
        );
      const unpage = wirePager(element, { pages: () => Math.max(1, Math.ceil(p.receipts.length / RECEIPTS_PAGE)), turn: draw });
      const unsort = wireTableSorts(element);
      return () => {
        unpage();
        unsort();
      };
    },
    form: { fields, save },
  });
}
