/** Comparing the readings of a statement PDF and staging one, or a merge
 *  (`maia::statement_readings`). Column 0 is the reading the statement is
 *  staged from, when it is among them. Rows are paired across readings by
 *  date, action and amount, and picked row by row; the cash check is worked
 *  out as you pick. */

import type { StatementReading } from "./api";
import { pairRows } from "./receiptCompare";

export type Row = Record<string, unknown>;

export interface Column {
  /** The reading's id. */
  id: string;
  label: string;
  note: string;
  current: boolean;
  /** What does not add up in it, as the server checked it. */
  checks: string[];
  rows: Row[];
  /** The model's own text and the page text it was sent. */
  rawText: string | null;
  inputText: string | null;
}

export interface PairRow {
  cells: (number | null)[];
  /** The column kept, or null to leave the row out. */
  pick: number | null;
  same: boolean;
}

export interface Comparison {
  columns: Column[];
  rows: PairRow[];
}

const num = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? Math.abs(v) : 0);

/** Cash the row moves: credit, less debit, less tax withheld. */
export const net = (r: Row): number => num(r.credit) - num(r.debit) - num(r.withheld);

const cents = (n: number): number => Math.round(n * 100);

function fit(a: Row, b: Row): number {
  const day = a.date === b.date;
  const action = String(a.action ?? "").toUpperCase() === String(b.action ?? "").toUpperCase();
  const amount = cents(net(a)) === cents(net(b));
  if (day && action && amount) return 3;
  if (day && action) return 1.5;
  if (action && amount) return 1;
  return 0;
}

const rowsOf = (parsed: unknown): Row[] => {
  const list = (parsed as { transactions?: unknown } | null)?.transactions;
  return Array.isArray(list) ? list.filter((x): x is Row => !!x && typeof x === "object") : [];
};

/** The usable readings as columns, the current one first, each distinct
 *  answer once. */
export function columnsOf(readings: StatementReading[], current: string | null, when: (ms: number) => string): Column[] {
  const ok = readings.filter((r) => r.outcome === "ok" && r.parsed);
  const ordered = [...ok.filter((r) => r.id === current), ...ok.filter((r) => r.id !== current)];
  const seen = new Set<string>();
  const columns: Column[] = [];
  for (const r of ordered) {
    const rows = rowsOf(r.parsed);
    const key = JSON.stringify(rows);
    if (seen.has(key)) continue;
    seen.add(key);
    columns.push({
      id: r.id,
      label: `${r.modelId} (${r.model})`,
      note: [r.id === current ? "staged" : "", when(r.createdAt), r.cause === "escalate" ? "better model" : r.cause === "reread" ? "read again" : r.cause === "resume" ? "after a restart" : ""].filter(Boolean).join(", "),
      current: r.id === current,
      checks: r.checks ?? [],
      rows,
      rawText: r.rawText ?? null,
      inputText: r.inputText ?? null,
    });
  }
  return columns;
}

/** A row as text, its empty fields left out and its keys in order: the final
 *  the server keeps spells out every field, a model's answer may not. */
const canonical = (r: Row | undefined): string =>
  r
    ? JSON.stringify(
        Object.keys(r)
          .filter((k) => r[k] !== null && r[k] !== undefined && r[k] !== "")
          .sort()
          .map((k) => [k, r[k]]),
      )
    : "null";
const same = (a: Row | undefined, b: Row | undefined): boolean => canonical(a) === canonical(b);

export function compare(columns: Column[]): Comparison {
  const rows = pairRows(
    columns.map((c) => c.rows),
    fit,
  ).map((cells): PairRow => {
    const present = cells.map((at, col) => (at === null ? undefined : columns[col].rows[at]));
    const first = present.find((x) => x !== undefined);
    // The staged reading's rows are kept; a row only another reading has waits to be picked.
    const pick = cells[0] !== null && columns[0]?.current ? 0 : columns[0]?.current ? null : cells.findIndex((x) => x !== null);
    return { cells, pick, same: present.every((x) => x !== undefined && same(x, first)) };
  });
  return { columns, rows };
}

export function cell(cmp: Comparison, row: PairRow, col: number): Row | undefined {
  const at = row.cells[col];
  return at === null ? undefined : cmp.columns[col].rows[at];
}

/** The rows kept, in order. */
export function merged(cmp: Comparison): Row[] {
  return cmp.rows.flatMap((row) => (row.pick === null ? [] : [cell(cmp, row, row.pick)].filter((x): x is Row => !!x)));
}

/** Picks one whole reading: its rows kept, every other row left out. */
export function pickColumn(cmp: Comparison, col: number): void {
  for (const row of cmp.rows) row.pick = row.cells[col] !== null ? col : null;
}

/** The column every kept row comes from, when the merge is one whole reading. */
export function wholeColumn(cmp: Comparison): number | null {
  const col = cmp.columns.findIndex((_, c) => cmp.rows.every((row) => (row.cells[c] === null ? row.pick === null : row.pick === c)));
  return col < 0 ? null : col;
}

/** Start cash plus the rows kept, against the end cash. */
export function cash(cmp: Comparison, opening: number | null, closing: number | null): { moved: number; off: number | null } {
  const moved = merged(cmp).reduce((s, r) => s + net(r), 0);
  return { moved, off: opening === null || closing === null ? null : Math.round((opening + moved - closing) * 100) / 100 };
}

/** One row in words. */
export function describe(r: Row | undefined): string {
  if (!r) return "";
  const amount = net(r);
  const money = `${amount < 0 ? "−" : "+"}${Math.abs(amount).toFixed(2)}`;
  const trade = typeof r.quantity === "number" ? ` ${r.quantity}${typeof r.price === "number" ? ` × ${r.price}` : ""}` : "";
  return `${r.date ?? "?"} ${r.action ?? ""} ${r.symbol ?? ""}${trade}: ${money}${num(r.withheld) ? ` (−${num(r.withheld).toFixed(2)} tax)` : ""}`.replace(/\s+/g, " ");
}
