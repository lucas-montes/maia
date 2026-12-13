/** A statement file's page, the way a receipt's works: the final reading's rows
 *  behind the staged entries, what does not add up, and an entry fixed where it
 *  stands. Pure, so it is tested without the page. */

import type { StatementLine } from "./api";
import { net, type Row } from "./statementCompare";

/** The actions of a Firstrade PDF that move cash. One of them with no amount
 *  was read without it. */
export const CASH_ACTIONS = ["BOUGHT", "SOLD", "DIVIDEND", "INTEREST", "WIRE", "FEE"];

/** Every action the entry form offers. */
export const ACTIONS = [...CASH_ACTIONS, "JOURNAL", "REC", "DELIVERED", "RECEIVED", "OTHER"];

const num = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? Math.abs(v) : 0);

/** A row of an action that moves cash, read with no amount at all. */
export function noAmount(r: Row): boolean {
  return CASH_ACTIONS.includes(String(r.action ?? "").toUpperCase()) && !num(r.debit) && !num(r.credit) && !num(r.withheld);
}

/** What the server kept of a PDF row on its line: `[date, action, description]`. */
function rawOf(line: StatementLine): [string, string, string] | null {
  const raw = (line.metadata as { raw?: unknown } | null)?.raw;
  return Array.isArray(raw) && raw.length >= 3 ? [String(raw[0]), String(raw[1]), String(raw[2])] : null;
}

/** Which final row each staged line came from, by its date, action and
 *  printed words; then by date and action alone. A line no row explains is
 *  left out. */
export function linkLines(lines: StatementLine[], rows: Row[]): Map<string, number> {
  const linked = new Map<string, number>();
  const used = new Set<number>();
  const upper = (v: unknown): string => String(v ?? "").toUpperCase();
  for (const strict of [true, false]) {
    for (const line of lines) {
      if (linked.has(line.id)) continue;
      const raw = rawOf(line);
      if (!raw) continue;
      const at = rows.findIndex((r, i) => !used.has(i) && r.date === raw[0] && upper(r.action) === upper(raw[1]) && (!strict || String(r.description ?? "") === raw[2]));
      if (at < 0) continue;
      linked.set(line.id, at);
      used.add(at);
    }
  }
  return linked;
}

export interface CashCheck {
  opening: number;
  closing: number;
  /** Cash the entries move. */
  moved: number;
  /** What the entries work out to. */
  worksOut: number;
  /** Works out less printed, to the cent; 0 when they agree. */
  off: number;
}

const cents = (n: number): number => Math.round(n * 100) / 100;

/** The start plus what the entries move, against the end printed. Null when
 *  the statement prints no start or end. */
export function cashCheck(opening: number | null | undefined, closing: number | null | undefined, moved: number): CashCheck | null {
  if (opening === null || opening === undefined || closing === null || closing === undefined) return null;
  const worksOut = cents(opening + moved);
  return { opening, closing, moved: cents(moved), worksOut, off: cents(worksOut - closing) };
}

/** Cash the rows of a PDF reading move. */
export const movedBy = (rows: Row[]): number => rows.reduce((s, r) => s + net(r), 0);

/** The entries dated outside the statement's period. */
export function outsidePeriod(lines: StatementLine[], start: string | null, end: string | null): number {
  if (!start || !end) return 0;
  const day = (ms: number): string => new Date(ms).toISOString().slice(0, 10);
  return lines.filter((l) => day(l.postedAt) < start.slice(0, 10) || day(l.postedAt) > end.slice(0, 10)).length;
}

/** Why the cash does not add up, in words. */
export function cashWhy(c: CashCheck): string {
  if (!c.off) return "";
  return c.off > 0
    ? "The entries leave more cash than the statement prints: an entry is probably missing, or read without its amount."
    : "The entries leave less cash than the statement prints: an entry may be read twice, or with too large an amount.";
}

/** The fields of the entry form, as typed. */
export type EntryDraft = Record<(typeof ENTRY_FIELDS)[number][0], string>;

/** The entry form: field, label, kind. */
export const ENTRY_FIELDS = [
  ["date", "Date", "date"],
  ["action", "Action", "action"],
  ["symbol", "Symbol", "text"],
  ["description", "Printed", "text"],
  ["quantity", "Quantity", "number"],
  ["price", "Price", "number"],
  ["debit", "Debit, cash out", "number"],
  ["credit", "Credit, cash in", "number"],
  ["withheld", "Tax withheld", "number"],
] as const;

const text = (v: unknown): string => (v === null || v === undefined ? "" : String(v));

/** A row as the form shows it. */
export function draftOf(r: Row | null): EntryDraft {
  const out = {} as EntryDraft;
  for (const [key] of ENTRY_FIELDS) out[key] = text(r?.[key]);
  if (!r) out.action = "FEE";
  return out;
}

/** "1,636.80" or "1636,80" as a number; null when empty. */
function amount(raw: string): number | null | "bad" {
  const t = raw.trim().replace(/\s/g, "");
  if (!t) return null;
  const normal = /^\d{1,3}(,\d{3})+(\.\d+)?$/.test(t) ? t.replace(/,/g, "") : t.replace(",", ".");
  const n = Number(normal);
  return Number.isFinite(n) ? n : "bad";
}

/** The form back as a row: the fields the user left alone keep their value,
 *  amounts are magnitudes in their column. An error names the field. */
export function rowOf(draft: EntryDraft, before: Row | null): { row: Row } | { error: string } {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(draft.date)) return { error: "The date is not a day" };
  if (!draft.action.trim()) return { error: "Choose an action" };
  const row: Row = { ...(before ?? {}) };
  row.date = draft.date;
  row.action = draft.action.trim().toUpperCase();
  row.description = draft.description.trim();
  const symbol = draft.symbol.trim().toUpperCase();
  if (symbol) row.symbol = symbol;
  else delete row.symbol;
  for (const key of ["quantity", "price", "debit", "credit", "withheld"] as const) {
    const n = amount(draft[key]);
    if (n === "bad") return { error: `${ENTRY_FIELDS.find(([k]) => k === key)![1]} is not a number` };
    if (n === null) delete row[key];
    else row[key] = ["debit", "credit", "withheld"].includes(key) ? Math.abs(n) : n;
  }
  return { row };
}

/** The final rows with entry [at] replaced by [row], added when [at] is null,
 *  or taken out when [row] is null. */
export function withRow(rows: Row[], at: number | null, row: Row | null): Row[] {
  if (at === null) return row ? [...rows, row] : rows;
  return row ? rows.map((r, i) => (i === at ? row : r)) : rows.filter((_, i) => i !== at);
}
