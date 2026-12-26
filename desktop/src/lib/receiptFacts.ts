import type { ReceiptIssue, StoreDetails } from "./api";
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

/** Why the server says the date is missing or wrong, and a likely fix
 *  (`yyyy-mm-dd`); null when it does not. `sentAt` is when the picture came in. */
export function dateDoubt(r: Reading, sentAt: number, issues: ReceiptIssue[] | undefined): { why: string; fix: string | null } | null {
  const issue = issues?.find((i) => i.code === "date");
  if (!issue) return null;
  const day = /^(\d{4})-(\d{2})-(\d{2})/.exec(r.date ?? "");
  const sent = new Date(sentAt);
  const sentDay = Date.UTC(sent.getUTCFullYear(), sent.getUTCMonth(), sent.getUTCDate());
  // The year is the usual misreading: try the day and month in the year it was sent, or the one before.
  const fixFor = (): string | null => {
    if (!day) return null;
    for (const year of [sent.getUTCFullYear(), sent.getUTCFullYear() - 1]) {
      const t = Date.UTC(year, Number(day[2]) - 1, Number(day[3]));
      if (t <= sentDay + DAY_MS && t >= sentDay - 366 * DAY_MS) return `${year}-${day[2]}-${day[3]}`;
    }
    return null;
  };
  return { why: issue.detail || "No date was read", fix: fixFor() };
}

/** The printed total beside what the lines make. */
export interface Totals {
  printed: number | null;
  /** Every line's price, less the receipt-wide discounts. */
  lines: number;
  /** The receipt-wide discounts counted: not the ones that repeat the lines'. */
  discounts: number;
  /** The lines' own discounts; each line's price is after its own. */
  lineDiscounts: number;
  /** Receipt-wide discounts the reading lists that are the lines' own again
   *  (one by one, or their sum as a "total discount"): not counted twice. */
  repeated: number;
  /** What the lines came to before any discount. */
  beforeDiscounts: number;
  /** Every discount: `beforeDiscounts − savings = lines`. */
  savings: number;
  /** The lines' prices already have the receipt-wide discounts taken off, so they are not again. */
  included: boolean;
  /** printed − lines; null without a printed total. */
  difference: number | null;
  agree: boolean;
}

const round = (n: number): number => Math.round(n * 100) / 100;

/** Splits the receipt-wide discounts into those that are a line's own discount
 *  again (or the sum of the lines' discounts, printed as a total) and the rest. */
export function splitDiscounts(r: Reading): { kept: Reading["discounts"]; repeated: Reading["discounts"] } {
  const own = r.items.map((l) => l.discount ?? 0).filter((d) => d > 0);
  const lineSum = round(own.reduce((s, d) => s + d, 0));
  const same = (a: number, b: number): boolean => Math.abs(a - b) < 0.005;
  const kept: Reading["discounts"] = [];
  const repeated: Reading["discounts"] = [];
  for (const d of r.discounts) {
    const i = own.findIndex((x) => same(x, d.amount));
    if (i >= 0) {
      own.splice(i, 1);
      repeated.push(d);
    } else if (lineSum > 0 && same(lineSum, d.amount)) repeated.push(d);
    else kept.push(d);
  }
  return { kept, repeated };
}

export function totals(r: Reading): Totals {
  const sum = round(r.items.reduce((s, l) => s + l.price, 0));
  const lineDiscounts = round(r.items.reduce((s, l) => s + (l.discount && l.discount > 0 ? l.discount : 0), 0));
  // As the server's check: cash may be rounded to five cents.
  const slack = r.paymentMethod === "cash" ? 0.051 : 0.011;
  const makes = (n: number): boolean => r.total !== null && Math.abs(round(r.total - n)) <= slack;
  const counted = (list: Reading["discounts"]) => {
    const discounts = round(list.reduce((s, d) => s + d.amount, 0));
    const included = discounts !== 0 && !makes(sum - discounts) && makes(sum);
    const lines = included ? sum : round(sum - discounts);
    return { discounts, included, lines, agree: makes(lines) };
  };
  const split = splitDiscounts(r);
  // A receipt-wide discount that only looks like a line's is kept when that is what makes the total.
  const asSplit = counted(split.kept);
  const asRead = counted(r.discounts);
  const useRead = !asSplit.agree && asRead.agree;
  const { discounts, included, lines, agree } = useRead ? asRead : asSplit;
  const repeated = useRead ? 0 : round(split.repeated.reduce((s, d) => s + d.amount, 0));
  const savings = round(lineDiscounts + discounts);
  const difference = r.total === null ? null : round(r.total - lines);
  return { printed: r.total, lines, discounts, lineDiscounts, repeated, beforeDiscounts: round(lines + savings), savings, included, difference, agree };
}

/** How the receipt was paid, in words; "" when it does not say. */
export function paidWith(r: Reading): string {
  const method = r.paymentMethod === "card" ? "Card" : r.paymentMethod === "cash" ? "Cash" : r.paymentMethod === "other" ? "Other" : "";
  if (r.cardLast4) return `${method || "Card"} ·${r.cardLast4}`;
  return method;
}
