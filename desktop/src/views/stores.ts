import { api, isEnvelopeFailure, type Receipt } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { readReading } from "../lib/receiptReading";
import { mountListPage } from "../ui/listPage";
import { loadStores, shortDate, type StoreRow } from "./foodData";
import { mountStore } from "./store";

/** The day a receipt is from, read off it, or when it was sent. */
export function receiptDate(r: Receipt): number {
  const day = readReading(r.parsedJson)?.date?.slice(0, 10) ?? "";
  return /^\d{4}-\d{2}-\d{2}$/.test(day) ? new Date(`${day}T12:00:00`).getTime() : r.createdAt;
}

export async function loadReceipts(): Promise<Receipt[]> {
  const res = await api.listReceipts();
  const failure = isEnvelopeFailure(res);
  if (failure) throw new Error(failure);
  return res.data ?? [];
}

type Row = StoreRow & { lastReceipt: number | null };

const taxText = (s: StoreRow): string => (s.taxId ? `${s.taxIdKind ? `${s.taxIdKind} ` : ""}${s.taxId}` : "");

/** Stores: where they are and what identifies them, a page at a time. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountStore(root, item);
  return mountListPage<Row>(root, {
    view: "stores",
    title: "Stores",
    noun: ["store", "stores"],
    id: (s) => s.id,
    load: async () => {
      const [stores, receipts] = await Promise.all([loadStores(), loadReceipts().catch(() => [])]);
      const last = new Map<string, number>();
      for (const r of receipts) if (r.storeId) last.set(r.storeId, Math.max(last.get(r.storeId) ?? 0, receiptDate(r)));
      return stores.map((s) => ({ ...s, lastReceipt: last.get(s.id) ?? null }));
    },
    text: (s) => [s.name, s.brand, s.legalName, s.city, s.taxId, s.vatNumber].filter(Boolean).join(" "),
    columns: [
      { title: "Store", sort: (s) => s.name, cell: (s) => escapeHtml(s.name) },
      { title: "City", sort: (s) => s.city, cell: (s) => `<span class="ui-note">${escapeHtml(s.city ?? "–")}</span>`, hide: "narrow" },
      { title: "Country", sort: (s) => s.country, cell: (s) => `<span class="ui-note">${escapeHtml(s.country ?? "–")}</span>`, hide: "medium" },
      { title: "Tax number", sort: (s) => taxText(s) || null, cell: (s) => `<span class="ui-note">${escapeHtml(taxText(s) || "–")}</span>`, hide: "medium" },
      { title: "Receipts", sort: (s) => s.receiptCount, cell: (s) => s.receiptCount.toLocaleString(), number: true },
      { title: "Prices", sort: (s) => s.priceCount, cell: (s) => s.priceCount.toLocaleString(), number: true, hide: "narrow" },
      { title: "Last receipt", sort: (s) => s.lastReceipt, cell: (s) => `<span class="ui-note">${s.lastReceipt ? escapeHtml(shortDate(s.lastReceipt)) : "Never"}</span>`, number: true },
    ],
    filters: [
      {
        name: "country",
        all: "All countries",
        options: (rows) => [...new Set(rows.map((s) => s.country).filter((c): c is string => Boolean(c)))].sort().map((c) => [c, c]),
        match: (s, value) => s.country === value,
      },
    ],
    empty: { title: "No stores yet", how: "Stores are added when a receipt is confirmed, or with New store." },
    create: "New store",
  });
}
