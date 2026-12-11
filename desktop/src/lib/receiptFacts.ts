import type { ReceiptCheck, StoreDetails } from "./api";
import type { Reading } from "./receiptReading";

/* What the receipt page says about the shop, the date and the total, worked out
   from the reading: pure, so the page only draws it. */

/** An identifier the store has not got and the reading has: `key` is the
 *  `PUT /stores/:id/details` key (camelCase). */
export interface Enrichment {
  key: string;
  label: string;
  value: string;
}

/** What the receipt could add to its shop. Only empty columns are offered: a
 *  different value means a different shop, never an update. */
export function storeEnrichment(store: StoreDetails, r: Reading): Enrichment[] {
  const offer: [keyof StoreDetails, string, string | null][] = [
    ["legalName", "legal name", r.merchant],
    ["brand", "brand", r.brand],
    ["country", "country", r.country],
    ["taxId", "tax number", r.taxId],
    ["vatNumber", "VAT number", r.vatNumber],
    ["address", "address", r.address],
    ["postcode", "postcode", r.postcode],
    ["city", "city", r.city],
    ["website", "website", r.website],
  ];
  const out: Enrichment[] = offer.filter(([key, , value]) => value && !store[key]).map(([key, label, value]) => ({ key, label, value: value! }));
  // A tax number goes with its kind.
  const tax = out.find((e) => e.key === "taxId");
  if (tax && r.taxIdKind && !store.taxIdKind) out.push({ key: "taxIdKind", label: "tax number kind", value: r.taxIdKind });
  return out;
}

const DAY_MS = 86_400_000;

/** Why the date looks wrong, and a likely fix (`yyyy-mm-dd`); null when it looks
 *  right. `sentAt` is when the picture came in: a receipt is never from after
 *  it, and rarely from long before. */
export function dateDoubt(r: Reading, sentAt: number, checks: ReceiptCheck[] | undefined): { why: string; fix: string | null } | null {
  const day = /^(\d{4})-(\d{2})-(\d{2})/.exec(r.date ?? "");
  if (!day) return { why: r.date ? `“${r.date}” is not a date` : "No date was read", fix: null };
  const at = Date.UTC(Number(day[1]), Number(day[2]) - 1, Number(day[3]));
  const sent = new Date(sentAt);
  const sentDay = Date.UTC(sent.getUTCFullYear(), sent.getUTCMonth(), sent.getUTCDate());
  const gap = Math.round((at - sentDay) / DAY_MS);
  const failed = checks?.find((c) => c.name === "date" && c.status === "failed");
  // The year is the usual misreading: try the day and month in the year it was sent, or the one before.
  const fixFor = (): string | null => {
    for (const year of [sent.getUTCFullYear(), sent.getUTCFullYear() - 1]) {
      const t = Date.UTC(year, Number(day[2]) - 1, Number(day[3]));
      if (t <= sentDay + DAY_MS && t >= sentDay - 366 * DAY_MS) return `${year}-${day[2]}-${day[3]}`;
    }
    return null;
  };
  const span = (days: number): string => {
    const n = Math.abs(days);
    return n >= 730 ? `${Math.round(n / 365)} years` : n >= 60 ? `${Math.round(n / 30)} months` : `${n} day${n === 1 ? "" : "s"}`;
  };
  if (gap > 1) return { why: `${span(gap)} after it was sent`, fix: fixFor() };
  if (gap < -400) return { why: `${span(gap)} before it was sent`, fix: fixFor() };
  return failed ? { why: failed.detail, fix: null } : null;
}

/** The printed total beside what the lines make. */
export interface Totals {
  printed: number | null;
  /** Every line's price, less the receipt-wide discounts. */
  lines: number;
  discounts: number;
  /** printed − lines; null without a printed total. */
  difference: number | null;
  agree: boolean;
}

export function totals(r: Reading): Totals {
  const round = (n: number): number => Math.round(n * 100) / 100;
  const discounts = round(r.discounts.reduce((s, d) => s + d.amount, 0));
  const lines = round(r.items.reduce((s, l) => s + l.price, 0) - discounts);
  const difference = r.total === null ? null : round(r.total - lines);
  // As the server's check: cash may be rounded to five cents.
  const slack = r.paymentMethod === "cash" ? 0.051 : 0.011;
  return { printed: r.total, lines, discounts, difference, agree: difference !== null && Math.abs(difference) <= slack };
}

/** How the receipt was paid, in words; "" when it does not say. */
export function paidWith(r: Reading): string {
  const method = r.paymentMethod === "card" ? "Card" : r.paymentMethod === "cash" ? "Cash" : r.paymentMethod === "other" ? "Other" : "";
  if (r.cardLast4) return `${method || "Card"} ·${r.cardLast4}`;
  return method;
}
