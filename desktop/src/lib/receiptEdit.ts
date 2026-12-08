/** Correcting a reading: the form's draft, and what it sends to the server
 *  (`maia::matching::correct`). The draft holds text, as typed. Fields the form
 *  does not show (VAT, address, codes) are carried over from the reading. */

export interface DraftLine {
  /** The line of the stored reading this was; null for an added one. */
  from: number | null;
  name: string;
  quantity: string;
  unit: string;
  unitPrice: string;
  discount: string;
  price: string;
  kind: string;
}

export interface DraftDiscount {
  description: string;
  amount: string;
}

export interface Draft {
  merchant: string;
  brand: string;
  country: string;
  taxId: string;
  taxIdKind: string;
  /** `yyyy-mm-dd`, or "" when the reading's date cannot be read. */
  day: string;
  total: string;
  currency: string;
  paymentMethod: string;
  cardLast4: string;
  lines: DraftLine[];
  discounts: DraftDiscount[];
}

export interface Correction {
  base: string;
  reading: Record<string, unknown>;
  from: (number | null)[];
}

type Raw = Record<string, unknown>;

export const UNITS = ["pcs", "kg", "g", "l", "ml", "m"];
export const KINDS = ["product", "deposit", "bag", "fee", "other"];

const text = (v: unknown): string => (v === null || v === undefined ? "" : String(v));
const rows = (v: unknown): Raw[] => (Array.isArray(v) ? (v as Raw[]) : []);

/** A typed number, with a decimal comma or point; null when empty, NaN when
 *  it is not a number. */
export function parseNumber(typed: string): number | null {
  const t = typed.trim().replace(/\s/g, "").replace(",", ".");
  if (t === "") return null;
  return /^-?\d*\.?\d+$|^-?\d+\.$/.test(t) ? Number(t) : NaN;
}

/** The day in the date forms the server reads. */
function dayOf(date: string): string {
  const iso = /^(\d{4}-\d{2}-\d{2})/.exec(date.trim());
  if (iso) return iso[1];
  const local = /^(\d{2})[./](\d{2})[./](\d{4})/.exec(date.trim());
  return local ? `${local[3]}-${local[2]}-${local[1]}` : "";
}

export function emptyLine(): DraftLine {
  return { from: null, name: "", quantity: "", unit: "", unitPrice: "", discount: "", price: "", kind: "product" };
}

/** The stored reading as a draft; throws when it is not readable JSON. */
export function draftOf(parsedJson: string): Draft {
  const r = JSON.parse(parsedJson) as Raw;
  return {
    merchant: text(r.merchant),
    brand: text(r.brand),
    country: text(r.country),
    taxId: text(r.tax_id),
    taxIdKind: text(r.tax_id_kind),
    day: dayOf(text(r.date)),
    total: text(r.total),
    currency: text(r.currency),
    paymentMethod: text(r.payment_method),
    cardLast4: text(r.card_last4),
    lines: rows(r.items).map((it, i) => ({
      from: i,
      name: text(it.name),
      quantity: text(it.quantity),
      unit: text(it.unit),
      unitPrice: text(it.unit_price),
      discount: text(it.discount),
      price: text(it.price),
      kind: KINDS.includes(text(it.kind)) ? text(it.kind) : "product",
    })),
    discounts: rows(r.discounts).map((d) => ({ description: text(d.description), amount: text(d.amount) })),
  };
}

/** What the lines less the discounts come to, beside the total. Numbers that
 *  cannot be read yet count as nothing. */
export function sums(d: Draft): { lines: number; total: number; agree: boolean } {
  const n = (t: string): number => parseNumber(t) || 0;
  const lines = d.lines.reduce((s, l) => s + n(l.price), 0) - d.discounts.reduce((s, x) => s + n(x.amount), 0);
  const total = n(d.total);
  // As the server's check: cash may be rounded to five cents.
  const slack = d.paymentMethod === "cash" ? 0.051 : 0.011;
  return { lines, total, agree: Math.abs(lines - total) <= slack };
}

/** The correction to send, or what is wrong with the draft. */
export function correctionOf(parsedJson: string, d: Draft): { correction: Correction } | { error: string } {
  const r = JSON.parse(parsedJson) as Raw;
  const problems: string[] = [];
  const number = (typed: string, what: string, required: boolean): number | null => {
    const n = parseNumber(typed);
    if (Number.isNaN(n)) problems.push(`${what}: “${typed.trim()}” is not a number`);
    else if (n === null && required) problems.push(`${what} is missing`);
    return n;
  };
  const optional = (t: string): string | null => t.trim() || null;

  if (!d.merchant.trim()) problems.push("The shop's name is missing");
  if (!d.day) problems.push("The date is missing");
  const total = number(d.total, "Total", true);
  const currency = d.currency.trim().toUpperCase();
  const oldCurrency = text(r.currency);
  const oldItems = rows(r.items);
  const items = d.lines.map((l, i) => {
    const what = l.name.trim() || `Line ${i + 1}`;
    if (!l.name.trim()) problems.push(`Line ${i + 1} has no name`);
    const old = l.from === null ? {} : oldItems[l.from];
    const was = text(old.currency);
    return {
      ...old,
      name: l.name.trim(),
      quantity: number(l.quantity, `${what}, quantity`, false),
      unit: optional(l.unit),
      unit_price: number(l.unitPrice, `${what}, unit price`, false),
      discount: number(l.discount, `${what}, discount`, false),
      price: number(l.price, `${what}, price`, true),
      kind: l.kind,
      // A line in the receipt's currency follows it.
      currency: was && was !== oldCurrency ? was : currency,
    };
  });
  const discounts = d.discounts.map((x, i) => ({
    description: x.description.trim() || "Discount",
    amount: number(x.amount, x.description.trim() || `Discount ${i + 1}`, true),
  }));
  if (problems.length) return { error: problems.join(" · ") };

  const date = text(r.date);
  // Keep the time when only the day was corrected.
  const time = /^\d{4}-\d{2}-\d{2}([T ].*)$/.exec(date.trim())?.[1] ?? "";
  return {
    correction: {
      base: parsedJson,
      from: d.lines.map((l) => l.from),
      reading: {
        ...r,
        merchant: d.merchant.trim(),
        brand: optional(d.brand),
        country: optional(d.country)?.toUpperCase() ?? null,
        tax_id: optional(d.taxId),
        tax_id_kind: optional(d.taxIdKind),
        date: d.day === dayOf(date) ? date : `${d.day}${time}`,
        total,
        currency,
        payment_method: optional(d.paymentMethod),
        card_last4: optional(d.cardLast4),
        items,
        discounts,
      },
    },
  };
}
