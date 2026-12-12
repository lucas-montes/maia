/** Comparing a receipt's readings and merging them by hand
 *  (server/context/receipts/reading.md). Column 0 is the current reading,
 *  the base the merge is saved against; the others are other models' readings.
 *  Single fields are picked one by one; lines, VAT rows and discounts are
 *  paired across the readings and picked row by row. The result is saved as a
 *  correction (`PUT /receipt-pictures/:id/reading`). */

type Raw = Record<string, unknown>;

export interface Column {
  key: string;
  /** Who read it, e.g. `gemini-pro (gemini-2.5-pro)`. */
  label: string;
  /** When, or "current". */
  note: string;
  raw: Raw;
}

export interface FieldRow {
  key: string;
  label: string;
  /** As shown, one per column; null when that reading has none. */
  values: (string | null)[];
  same: boolean;
  /** The column kept. */
  pick: number;
}

export interface PairRow {
  /** Index into that column's list, or null when it has no such row. */
  cells: (number | null)[];
  /** The column kept, or null to leave the row out. */
  pick: number | null;
  same: boolean;
}

export type Group = "items" | "vat" | "discounts";

export interface Comparison {
  columns: Column[];
  fields: FieldRow[];
  items: PairRow[];
  vat: PairRow[];
  discounts: PairRow[];
}

export const FIELDS: [string, string][] = [
  ["merchant", "Issued by"],
  ["brand", "Brand"],
  ["tax_id", "Tax number"],
  ["tax_id_kind", "Tax number kind"],
  ["vat_number", "VAT number"],
  ["address", "Address"],
  ["postcode", "Postcode"],
  ["city", "City"],
  ["country", "Country"],
  ["branch", "Branch"],
  ["website", "Website"],
  ["date", "Date"],
  ["receipt_number", "Receipt number"],
  ["payment_method", "Paid by"],
  ["card_last4", "Card"],
  ["subtotal", "Subtotal"],
  ["total", "Total"],
  ["currency", "Currency"],
  ["loyalty", "Loyalty"],
];

const shown = (v: unknown): string | null => {
  if (v === null || v === undefined) return null;
  if (typeof v === "string") return v.trim() || null;
  if (typeof v === "number") return Number.isFinite(v) ? String(v) : null;
  return JSON.stringify(v);
};

const list = (raw: Raw, group: Group): Raw[] => {
  const v = raw[group];
  return Array.isArray(v) ? v.filter((x): x is Raw => !!x && typeof x === "object") : [];
};

const cents = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? Math.round(v * 100) : null);

const words = (v: unknown): string[] =>
  String(v ?? "")
    .toLowerCase()
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .split(/[^a-z0-9]+/)
    .filter(Boolean);

/** How alike two printed names are, 0 to 1: shared words over all words. */
export function likeness(a: unknown, b: unknown): number {
  const x = new Set(words(a));
  const y = new Set(words(b));
  if (!x.size || !y.size) return 0;
  const shared = [...x].filter((w) => y.has(w)).length;
  const joined = words(a).join("");
  const other = words(b).join("");
  const contained = joined.includes(other) || other.includes(joined) ? 0.5 : 0;
  return Math.max(shared / new Set([...x, ...y]).size, contained);
}

/** How well two rows of a group pair up; 0 is not at all. */
function fit(group: Group, a: Raw, b: Raw): number {
  if (group === "vat") return cents(a.rate) !== null && cents(a.rate) === cents(b.rate) ? 1 : 0;
  if (group === "discounts") {
    const amount = cents(a.amount) !== null && cents(a.amount) === cents(b.amount);
    const name = likeness(a.description, b.description);
    return amount ? 1 + name : name >= 0.5 ? name : 0;
  }
  const price = cents(a.price) !== null && cents(a.price) === cents(b.price);
  const name = likeness(a.name, b.name);
  if (price && name >= 0.3) return 2 + name;
  if (name >= 0.6) return 1 + name;
  if (price && name > 0) return 0.5 + name;
  return 0;
}

const sameRow = (a: Raw | undefined, b: Raw | undefined): boolean => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/** Pairs rows across lists, the first list's order first: each row of the
 *  result holds, per list, the index of its row there or null. A row only a
 *  later list has goes after the row its predecessor is in. [fit] scores two
 *  rows; 0 is not a pair. Best pairs are taken first, so a strong match is
 *  not taken by a weak one. */
export function pairRows<T>(lists: T[][], fit: (a: T, b: T) => number): (number | null)[][] {
  const n = lists.length;
  const rows: (number | null)[][] = (lists[0] ?? []).map((_, i) => [i, ...Array(n - 1).fill(null)]);
  for (let c = 1; c < n; c++) {
    const mine = lists[c];
    const options: { score: number; row: number; line: number }[] = [];
    rows.forEach((cells, row) => {
      for (let line = 0; line < mine.length; line++) {
        let best = 0;
        cells.forEach((at, col) => {
          if (at !== null && col < c) best = Math.max(best, fit(lists[col][at], mine[line]));
        });
        if (best > 0) options.push({ score: best - Math.abs(row - line) * 0.001, row, line });
      }
    });
    options.sort((a, b) => b.score - a.score);
    const taken = new Set<number>();
    for (const o of options) {
      if (rows[o.row][c] !== null || taken.has(o.line)) continue;
      rows[o.row][c] = o.line;
      taken.add(o.line);
    }
    for (let line = 0; line < mine.length; line++) {
      if (taken.has(line)) continue;
      const row: (number | null)[] = Array(n).fill(null);
      row[c] = line;
      const previous = rows.findIndex((cells) => cells[c] === line - 1);
      rows.splice(line === 0 ? 0 : previous < 0 ? rows.length : previous + 1, 0, row);
    }
  }
  return rows;
}

/** Pairs one group's rows across the columns, the base's order first. */
export function pair(columns: Column[], group: Group): PairRow[] {
  const rows = pairRows(
    columns.map((c) => list(c.raw, group)),
    (a, b) => fit(group, a, b),
  );
  return rows.map((cells) => {
    const present = cells.map((at, col) => (at === null ? undefined : list(columns[col].raw, group)[at]));
    const first = present.find((x) => x !== undefined);
    return {
      cells,
      // Kept as the current reading has it; a row only another reading has is left out until picked.
      pick: cells[0] !== null ? 0 : null,
      same: present.every((x) => x !== undefined && sameRow(x, first)),
    };
  });
}

/** Lays the readings side by side. Column 0 is the base. */
export function compare(columns: Column[]): Comparison {
  const fields = FIELDS.map(([key, label]): FieldRow => {
    const values = columns.map((c) => shown(c.raw[key]));
    const first = values.find((v) => v !== null) ?? null;
    const pick = values[0] !== null ? 0 : Math.max(0, values.findIndex((v) => v !== null));
    return { key, label, values, same: values.every((v) => v === first), pick };
  }).filter((f) => f.values.some((v) => v !== null));
  return { columns, fields, items: pair(columns, "items"), vat: pair(columns, "vat"), discounts: pair(columns, "discounts") };
}

/** One row of a group, in words. */
export function describe(group: Group, row: Raw | undefined): string {
  if (!row) return "";
  const n = (v: unknown): string => (typeof v === "number" ? v.toFixed(2) : String(v ?? ""));
  if (group === "vat") return `${row.rate}%: ${n(row.amount)}${typeof row.base === "number" ? ` on ${n(row.base)}` : ""}`;
  if (group === "discounts") return `${row.description ?? "Discount"} −${n(row.amount)}`;
  const qty = typeof row.quantity === "number" ? ` × ${row.quantity}${row.unit ? ` ${row.unit}` : ""}` : "";
  return `${row.name ?? ""}${qty}: ${n(row.price)}`;
}

/** The row of [group] at [cells[col]] in that column. */
export function cell(cmp: Comparison, group: Group, row: PairRow, col: number): Raw | undefined {
  const at = row.cells[col];
  return at === null ? undefined : list(cmp.columns[col].raw, group)[at];
}

const kept = (cmp: Comparison, group: Group): Raw[] =>
  cmp[group].flatMap((row) => (row.pick === null ? [] : [cell(cmp, group, row, row.pick)].filter((x): x is Raw => !!x)));

/** The merged reading and, for each of its lines, the base line it was; null
 *  for a line the base did not have. A line paired with a base line keeps
 *  that line's place, so its ingredient stays matched. */
export function merged(cmp: Comparison): { reading: Raw; from: (number | null)[] } {
  const reading: Raw = { ...(cmp.columns[0]?.raw ?? {}) };
  for (const f of cmp.fields) reading[f.key] = cmp.columns[f.pick].raw[f.key] ?? null;
  reading.items = kept(cmp, "items");
  reading.vat = kept(cmp, "vat");
  reading.discounts = kept(cmp, "discounts");
  const from = cmp.items.filter((row) => row.pick !== null && cell(cmp, "items", row, row.pick)).map((row) => row.cells[0]);
  return { reading, from };
}

/** The lines kept less the discounts kept, beside the total kept. */
export function chosenSum(cmp: Comparison): { lines: number; total: number | null; agree: boolean } {
  const { reading } = merged(cmp);
  const add = (rows: unknown, key: string): number =>
    (Array.isArray(rows) ? rows : []).reduce((s: number, r: Raw) => s + (typeof r[key] === "number" ? (r[key] as number) : 0), 0);
  const lines = add(reading.items, "price") - add(reading.discounts, "amount");
  const total = typeof reading.total === "number" ? reading.total : null;
  const slack = reading.payment_method === "cash" ? 0.051 : 0.011;
  return { lines, total, agree: total !== null && Math.abs(lines - total) <= slack };
}

/** The base's lines a merge leaves out. */
export function droppedLines(cmp: Comparison): number[] {
  return cmp.items.filter((row) => row.cells[0] !== null && row.pick === null).map((row) => row.cells[0] as number);
}

/** Whether anything differs from the base. */
export function changed(cmp: Comparison): boolean {
  return (
    cmp.fields.some((f) => f.pick !== 0 && f.values[f.pick] !== f.values[0]) ||
    (["items", "vat", "discounts"] as Group[]).some((g) =>
      cmp[g].some((row) => (row.pick === null ? row.cells[0] !== null : row.pick !== 0 && !sameRow(cell(cmp, g, row, row.pick), cell(cmp, g, row, 0)))),
    )
  );
}

/** Fields kept as numbers; every other field is text. */
const NUMERIC = new Set(["subtotal", "total"]);

/** The reading with the values typed into the final, by field key. An empty
 *  value clears the field; a number field that is not a number is an error. */
export function withTyped(reading: Raw, typed: Record<string, string>): { reading: Raw } | { error: string } {
  const out: Raw = { ...reading };
  for (const [key, value] of Object.entries(typed)) {
    const t = value.trim();
    if (!NUMERIC.has(key)) {
      out[key] = t || null;
      continue;
    }
    const n = Number(t.replace(",", "."));
    if (t && !Number.isFinite(n)) return { error: `${FIELDS.find(([k]) => k === key)?.[1] ?? key}: “${t}” is not a number` };
    out[key] = t ? n : null;
  }
  return { reading: out };
}

/** A final reading typed as JSON, as a correction of `base`: each of its lines
 *  paired with the base line it most likely was, so matched lines keep their
 *  ingredient. */
export function fromJsonText(base: string, text: string): { reading: Raw; from: (number | null)[] } | { error: string } {
  let reading: unknown;
  try {
    reading = JSON.parse(text);
  } catch (e) {
    return { error: `Not JSON: ${(e as Error).message}` };
  }
  if (!reading || typeof reading !== "object" || Array.isArray(reading)) return { error: "The reading must be one JSON object" };
  const r = reading as Raw;
  if (r.items !== undefined && !Array.isArray(r.items)) return { error: "“items” must be a list" };
  const old = list(JSON.parse(base) as Raw, "items");
  const mine = list(r, "items");
  const rows = pairRows([old, mine], (a, b) => fit("items", a, b));
  const from = mine.map((_, j) => rows.find((cells) => cells[1] === j)?.[0] ?? null);
  return { reading: r, from };
}

/** The groups a merged reading (`model_id` `merged`) took from each model, in
 *  words: "Shop, date from gemini-flash; lines from gemma". Its `rawText` holds
 *  `{base, groups: {shop: {modelId, readingId}}}`; null when it cannot be read. */
export function mergeSources(rawText: string | null | undefined): string | null {
  let groups: Record<string, { modelId?: string }>;
  try {
    groups = (JSON.parse(rawText ?? "") as { groups?: typeof groups }).groups ?? {};
  } catch {
    return null;
  }
  const names: Record<string, string> = { shop: "shop", date: "date", totals: "totals", vat: "VAT", lines: "lines" };
  const byModel = new Map<string, string[]>();
  for (const key of Object.keys(names)) {
    const model = groups[key]?.modelId;
    if (model) byModel.set(model, [...(byModel.get(model) ?? []), names[key]]);
  }
  if (!byModel.size) return null;
  const text = [...byModel].map(([model, gs]) => `${gs.join(", ")} from ${model}`).join("; ");
  return text[0].toUpperCase() + text.slice(1);
}
