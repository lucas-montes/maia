import type { FinanceTransaction } from "./api";

/** What the picker knows about a receipt: its parsed total, currency and day. */
export interface ReceiptFacts {
  id: string;
  total: number | null;
  currency: string | null;
  /** Epoch milliseconds, the receipt's own date. */
  date: number;
}

const DAY_MS = 86_400_000;

/** How far from the receipt's day an unsearched list reaches. A card payment
 *  can post a few days after the purchase. */
export const NEARBY_DAYS = 10;

/** A transaction can take this receipt when it is an expense or an income,
 *  not a trade, and holds no other receipt. The server enforces the same rule
 *  (`maia::receipt_links`); this only keeps the picker from offering a refusal. */
export function canTake(t: FinanceTransaction, receiptId: string): boolean {
  if (t.trade) return false;
  if (t.type !== "expense" && t.type !== "income") return false;
  return t.receiptId === null || t.receiptId === receiptId;
}

/** True when the transaction is for the receipt's amount, in its currency. */
export function sameAmount(t: FinanceTransaction, r: ReceiptFacts): boolean {
  if (r.total === null) return false;
  if (r.currency && r.currency.toUpperCase() !== t.currencyCode.toUpperCase()) return false;
  return Math.abs(Math.abs(t.amount) - r.total) < 0.005;
}

/** The transactions the picker offers, best first.
 *
 *  With no search, these are the ones within `NEARBY_DAYS` of the receipt's
 *  day: those for the same amount first, then by how close the amount is, then
 *  by how close the day is. A search reaches every transaction that can take
 *  the receipt, matched on its label, note, category and account. */
export function rankCandidates(
  transactions: FinanceTransaction[],
  r: ReceiptFacts,
  query: string,
  text: (t: FinanceTransaction) => string,
): FinanceTransaction[] {
  const q = query.trim().toLowerCase();
  const days = (t: FinanceTransaction): number => Math.abs(t.date - r.date) / DAY_MS;
  // Amounts in two currencies are not comparable: one in another currency
  // ranks after every one in the receipt's.
  const gap = (t: FinanceTransaction): number => {
    if (r.total === null) return 0;
    if (r.currency && r.currency.toUpperCase() !== t.currencyCode.toUpperCase()) return Number.MAX_VALUE;
    return Math.abs(Math.abs(t.amount) - r.total);
  };
  return transactions
    .filter((t) => canTake(t, r.id))
    .filter((t) => (q ? text(t).toLowerCase().includes(q) : days(t) <= NEARBY_DAYS))
    .sort(
      (a, b) =>
        Number(sameAmount(b, r)) - Number(sameAmount(a, r)) || gap(a) - gap(b) || days(a) - days(b),
    );
}

/** The payment search's filters. */
export interface PaymentFilters {
  text: string;
  /** exact: the receipt's amount; near: within 1 of it; any. */
  amount: "exact" | "near" | "any";
  /** Days either side of the receipt's day; null for any. */
  days: number | null;
  /** An account id, or "" for every one. */
  account: string;
}

/** One reason a transaction fits, or a way it does not quite. */
export interface Reason {
  words: string;
  good: boolean;
}

export interface PaymentRow {
  t: FinanceTransaction;
  reasons: Reason[];
  /** Linked to another receipt already: shown, not offered. */
  taken: boolean;
}

/** What the search knows about the receipt besides its amount and day. */
export interface ReceiptClues extends ReceiptFacts {
  /** Words of the shop's name, lower case, as they may appear in a description. */
  shop: string[];
  cardLast4: string | null;
}

/** The words of a shop's name worth looking for in a bank description. */
export function shopWords(...names: (string | null | undefined)[]): string[] {
  const skip = new Set(["d.o.o.", "doo", "d.d.", "k.d.", "sas", "sa", "gmbh", "ltd", "hrvatska", "france", "the"]);
  return [...new Set(names.flatMap((n) => (n ?? "").toLowerCase().split(/[\s,]+/)).filter((w) => w.length >= 3 && !skip.has(w)))];
}

/** Every expense or income the filters let through, best first, each with why it
 *  fits. Ones linked to another receipt come last, marked taken. */
export function searchPayments(transactions: FinanceTransaction[], r: ReceiptClues, f: PaymentFilters, text: (t: FinanceTransaction) => string): PaymentRow[] {
  const q = f.text.trim().toLowerCase();
  const dayGap = (t: FinanceTransaction): number => Math.round((startOfDay(t.date) - startOfDay(r.date)) / DAY_MS);
  const sameCurrency = (t: FinanceTransaction): boolean => !r.currency || r.currency.toUpperCase() === t.currencyCode.toUpperCase();
  const amountGap = (t: FinanceTransaction): number | null => (r.total === null || !sameCurrency(t) ? null : Math.round((Math.abs(t.amount) - r.total) * 100) / 100);
  const rows = transactions
    .filter((t) => !t.trade && (t.type === "expense" || t.type === "income"))
    .filter((t) => !f.account || t.accountId === f.account)
    .filter((t) => !q || text(t).toLowerCase().includes(q))
    .filter((t) => f.days === null || Math.abs(dayGap(t)) <= f.days)
    .filter((t) => {
      if (f.amount === "any" || r.total === null) return true;
      const gap = amountGap(t);
      return gap !== null && Math.abs(gap) <= (f.amount === "exact" ? 0.005 : 1);
    })
    .map((t): PaymentRow & { score: number } => {
      const reasons: Reason[] = [];
      let score = 0;
      const gap = amountGap(t);
      if (gap !== null && Math.abs(gap) < 0.005) {
        reasons.push({ words: "amount", good: true });
        score += 4;
      } else if (gap !== null) {
        reasons.push({ words: `${Math.abs(gap).toFixed(2)} ${gap > 0 ? "more" : "less"}`, good: false });
        // A tip or a deposit: close counts for something.
        if (Math.abs(gap) <= 1) score += 2;
      }
      else if (r.total !== null) reasons.push({ words: t.currencyCode, good: false });
      const days = dayGap(t);
      reasons.push({ words: days === 0 ? "same day" : `${Math.abs(days)} day${Math.abs(days) === 1 ? "" : "s"} ${days > 0 ? "after" : "before"}`, good: days >= 0 && days <= 5 });
      if (days >= 0 && days <= 5) score += 2;
      const said = text(t).toLowerCase();
      const word = r.shop.find((w) => said.includes(w));
      if (word) {
        reasons.push({ words: word.toUpperCase(), good: true });
        score += 3;
      }
      if (r.cardLast4 && said.includes(r.cardLast4)) {
        reasons.push({ words: `card ${r.cardLast4}`, good: true });
        score += 2;
      }
      const taken = t.receiptId !== null && t.receiptId !== r.id;
      return { t, reasons, taken, score: taken ? -100 + score : score + (t.receiptId === r.id ? 50 : 0) };
    });
  return rows.sort((a, b) => b.score - a.score || Math.abs(dayGap(a.t)) - Math.abs(dayGap(b.t))).map(({ t, reasons, taken }) => ({ t, reasons, taken }));
}

function startOfDay(ms: number): number {
  const d = new Date(ms);
  return Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
}
