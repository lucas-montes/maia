import type { FinanceAccount, FinanceTransaction } from "./api";

/* What the transactions say about money, apart from how it is drawn. Every
   amount is in the base currency (`amountBase`), as the balances are. */

type Tx = Pick<FinanceTransaction, "type" | "amountBase" | "accountId" | "toAccountId">;

/** What one transaction does to an account's balance: the server's
 *  `signed_effect`, so the two cannot disagree. */
export function effect(t: Tx, accountId: string): number {
  if (t.type === "income") return t.accountId === accountId ? t.amountBase : 0;
  if (t.type === "expense") return t.accountId === accountId ? -t.amountBase : 0;
  if (t.type === "transfer") return (t.toAccountId === accountId ? t.amountBase : 0) - (t.accountId === accountId ? t.amountBase : 0);
  return 0;
}

/** What a transaction does to all the accounts together: a transfer between
 *  two of them does nothing, one with a side missing counts as money in or out. */
export function netEffect(t: Tx): number {
  if (t.type === "income") return t.amountBase;
  if (t.type === "expense") return -t.amountBase;
  if (t.type === "transfer") return (t.toAccountId ? 0 : -t.amountBase) + (t.accountId ? 0 : t.amountBase);
  return 0;
}

export interface Point {
  date: number;
  value: number;
}

/** The balance of some accounts at points from `from` to `to`, worked back from
 *  today's: what came after a point is taken off again. */
export function balanceSeries(
  transactions: (Tx & { date: number })[],
  accounts: Pick<FinanceAccount, "id" | "balance">[],
  from: number,
  to: number,
  points = 120,
): Point[] {
  const ids = accounts.map((a) => a.id);
  const now = accounts.reduce((sum, a) => sum + (Number.isFinite(a.balance) ? a.balance : 0), 0);
  const moves = transactions
    .map((t) => ({ date: t.date, value: ids.reduce((sum, id) => sum + effect(t, id), 0) }))
    .filter((m) => m.value !== 0)
    .sort((a, b) => b.date - a.date);
  const series: Point[] = [];
  let value = now;
  let next = 0;
  for (let i = points; i >= 0; i--) {
    const date = from + ((to - from) * i) / points;
    while (next < moves.length && moves[next].date > date) value -= moves[next++].value;
    series.push({ date, value });
  }
  return series.reverse();
}

// ---- Who the money went to ----

const PREFIX =
  /^(card payment|paiement( par)? carte( cb)?|carte|cb|prélèvement( sepa)?|prlv( sepa)?|virement (émis|reçu|en votre faveur)( (vir inst|vir|web|inst))*( (vers|de))?|direct debit|transfer (to|from))\s+/i;

/** Who a transaction was with, from the bank's own wording: "Prélèvement SFR -
 *  SFR - SFR Prlvt SEPA 99-NLIS1P" is SFR. Up to the first reference (a long
 *  number, or digits mixed with letters), and four words at most. */
export function payeeOf(note: string | null): string {
  let text = (note ?? "").trim().replace(PREFIX, "");
  text = text.split(/\s+[-/]\s+|\s{2,}/)[0];
  const words: string[] = [];
  for (const word of text.split(/\s+/)) {
    if (!word || /\d{5}|\d\D|\D\d/.test(word) || words.length === 4) break;
    words.push(word);
  }
  return words.join(" ").replace(/[\s,.:;*-]+$/, "");
}

/** What a transaction is spent on or earned from, for a breakdown: its
 *  category, else who it was with, else its kind. */
export function purposeOf(t: Pick<FinanceTransaction, "category" | "note" | "type">): string {
  return t.category?.trim() || payeeOf(t.note) || (t.type === "income" ? "Income" : t.type === "expense" ? "Spending" : "Transfer");
}

export interface Part {
  name: string;
  value: number;
  /** Whether it stands for several smaller ones. */
  others: boolean;
}

/** Adds up by name, whatever the case ("SPAR" and "Spar" are one), largest
 *  first; past `top` the rest become one part. */
export function parts(entries: [name: string, value: number][], top: number): Part[] {
  const byKey = new Map<string, Part>();
  for (const [name, value] of entries) {
    const key = name.toLocaleLowerCase();
    const part = byKey.get(key);
    if (part) part.value += value;
    else byKey.set(key, { name, value, others: false });
  }
  const ranked = [...byKey.values()].filter((p) => p.value > 0).sort((a, b) => b.value - a.value);
  if (ranked.length <= top) return ranked;
  const rest = ranked.slice(top - 1);
  return [...ranked.slice(0, top - 1), { name: `${rest.length} others`, value: rest.reduce((s, p) => s + p.value, 0), others: true }];
}

export interface Flow {
  came: Part[];
  went: Part[];
  cameTotal: number;
  wentTotal: number;
}

/** Where the money of some accounts came from and went, between two moments.
 *  Money moving between two of them is neither. */
export function flow(transactions: FinanceTransaction[], accountIds: string[], from: number, to: number, top: number): Flow {
  const ids = new Set(accountIds);
  const came: [string, number][] = [];
  const went: [string, number][] = [];
  for (const t of transactions) {
    if (t.date < from || t.date > to) continue;
    const out = t.accountId !== null && ids.has(t.accountId);
    const into = t.toAccountId !== null && ids.has(t.toAccountId);
    if (t.type === "income" && out) came.push([purposeOf(t), t.amountBase]);
    else if (t.type === "expense" && out) went.push([purposeOf(t), t.amountBase]);
    else if (t.type === "transfer" && out !== into) {
      if (out) went.push([t.toAccountName ?? purposeOf(t), t.amountBase]);
      else came.push([t.accountName ?? purposeOf(t), t.amountBase]);
    }
  }
  const sum = (list: [string, number][]): number => list.reduce((s, [, v]) => s + v, 0);
  return { came: parts(came, top), went: parts(went, top), cameTotal: sum(came), wentTotal: sum(went) };
}

// ---- Periods ----

/** A month as one number, local time: year × 12 + month. */
export function monthOf(ms: number): number {
  const d = new Date(ms);
  return d.getFullYear() * 12 + d.getMonth();
}

export function monthStart(month: number): number {
  return new Date(Math.floor(month / 12), month % 12, 1).getTime();
}

export function monthName(month: number, form: "long" | "short" = "long", year = false): string {
  return new Date(Math.floor(month / 12), month % 12, 1).toLocaleDateString(undefined, { month: form, ...(year ? { year: "numeric" } : {}) });
}

/** Money in and out of all the accounts together. */
export function inOut(transactions: Tx[]): { in: number; out: number } {
  let into = 0;
  let out = 0;
  for (const t of transactions) {
    const n = netEffect(t);
    if (n > 0) into += n;
    else out -= n;
  }
  return { in: into, out };
}

/** The middle value: half the months spent more, half less. */
export function median(values: number[]): number | null {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const half = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[half] : (sorted[half - 1] + sorted[half]) / 2;
}

/** A whole amount: "1,297". */
export function whole(n: number): string {
  return Math.round(Math.abs(n)).toLocaleString();
}

/** An amount with cents: "1,297.40". */
export function cents(n: number): string {
  return Math.abs(n).toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** With its sign, none for nothing: "+794", "−1,007", "0". */
export function signed(n: number, format: (n: number) => string = whole): string {
  const shown = format(n);
  return /[1-9]/.test(shown) ? `${n < 0 ? "−" : "+"}${shown}` : shown;
}
