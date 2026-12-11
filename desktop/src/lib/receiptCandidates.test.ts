import { describe, expect, test } from "vitest";
import type { FinanceTransaction } from "./api";
import { canTake, rankCandidates, searchPayments, shopWords, type PaymentFilters, type ReceiptClues, type ReceiptFacts } from "./receiptCandidates";

const DAY = 86_400_000;
const receipt: ReceiptFacts = { id: "r1", total: 42.75, currency: "EUR", date: 100 * DAY };

function txn(id: string, over: Partial<FinanceTransaction> = {}): FinanceTransaction {
  return {
    id,
    type: "expense",
    amount: 10,
    currencyCode: "EUR",
    amountBase: 10,
    rateUsed: 1,
    category: null,
    date: 100 * DAY,
    note: id,
    receiptId: null,
    isDraft: false,
    accountId: "a",
    toAccountId: null,
    accountName: "Checking",
    toAccountName: null,
    trade: null,
    ...over,
  };
}

const text = (t: FinanceTransaction): string => `${t.note ?? ""} ${t.accountName ?? ""}`;

describe("canTake", () => {
  test("only an expense or an income without another receipt", () => {
    expect(canTake(txn("a"), "r1")).toBe(true);
    expect(canTake(txn("a", { type: "income" }), "r1")).toBe(true);
    expect(canTake(txn("a", { type: "transfer" }), "r1")).toBe(false);
    expect(canTake(txn("a", { trade: { side: "buy", symbol: "VOO", quantity: 1, price: 1 } }), "r1")).toBe(false);
    expect(canTake(txn("a", { receiptId: "r2" }), "r1")).toBe(false);
    expect(canTake(txn("a", { receiptId: "r1" }), "r1")).toBe(true);
  });
});

describe("rankCandidates", () => {
  test("the same amount comes first, then the closer amount, then the closer day", () => {
    const list = [
      txn("far-amount", { amount: 5 }),
      txn("close-amount", { amount: 40 }),
      txn("exact-later", { amount: 42.75, date: 103 * DAY }),
      txn("exact", { amount: 42.75, date: 101 * DAY }),
    ];
    expect(rankCandidates(list, receipt, "", text).map((t) => t.id)).toEqual([
      "exact",
      "exact-later",
      "close-amount",
      "far-amount",
    ]);
  });

  test("the same amount in another currency is not the same amount", () => {
    const list = [txn("usd", { amount: 42.75, currencyCode: "USD" }), txn("eur", { amount: 42.0 })];
    expect(rankCandidates(list, receipt, "", text)[0].id).toBe("eur");
  });

  test("an unsearched list stays near the receipt's day, a search reaches all", () => {
    const list = [txn("near"), txn("old", { date: 50 * DAY })];
    expect(rankCandidates(list, receipt, "", text).map((t) => t.id)).toEqual(["near"]);
    expect(rankCandidates(list, receipt, "old", text).map((t) => t.id)).toEqual(["old"]);
  });
});

describe("the payment search", () => {
  const day = (d: number): number => new Date(2026, 11, d, 12).getTime();
  const tx = (over: Partial<FinanceTransaction>): FinanceTransaction => ({
    id: "t", type: "expense", amount: -12.85, currencyCode: "EUR", amountBase: -12.85, rateUsed: 1, category: null, date: day(5), note: null,
    receiptId: null, isDraft: false, accountId: "a1", toAccountId: null, accountName: "Revolut", toAccountName: null, trade: null, ...over,
  });
  const clues: ReceiptClues = { id: "r1", total: 12.85, currency: "EUR", date: day(3), shop: shopWords("LIDL HRVATSKA d.o.o. k.d."), cardLast4: "6510" };
  const all: PaymentFilters = { text: "", amount: "any", days: null, account: "" };
  const words = (t: FinanceTransaction): string => t.note ?? "";

  test("best fit first, with its reasons", () => {
    const rows = searchPayments(
      [tx({ id: "kaufland", note: "KAUFLAND 3482", date: day(4) }), tx({ id: "lidl", note: "LIDL HRVATSKA ZAGREB 6510" }), tx({ id: "more", note: "LIDL HRV", amount: -13.85, date: day(3) })],
      clues, all, words,
    );
    expect(rows.map((r) => r.t.id)).toEqual(["lidl", "more", "kaufland"]);
    expect(rows[0].reasons.map((x) => x.words)).toEqual(["amount", "2 days after", "LIDL", "card 6510"]);
    expect(rows[1].reasons[0]).toEqual({ words: "1.00 more", good: false });
  });

  test("filters by amount, days, account and text", () => {
    const list = [tx({ id: "exact" }), tx({ id: "near", amount: -13.5 }), tx({ id: "far", date: day(28) }), tx({ id: "other", accountId: "a2" })];
    expect(searchPayments(list, clues, { ...all, amount: "exact", days: 7, account: "a1" }, words).map((r) => r.t.id)).toEqual(["exact"]);
    expect(searchPayments(list, clues, { ...all, amount: "near", days: 7, account: "a1" }, words).map((r) => r.t.id)).toEqual(["exact", "near"]);
    expect(searchPayments([tx({ id: "x", note: "spar" })], clues, { ...all, text: "lidl" }, words)).toEqual([]);
  });

  test("one linked to another receipt is last and taken; trades and transfers never show", () => {
    const rows = searchPayments([tx({ id: "taken", receiptId: "r2" }), tx({ id: "free", date: day(20) }), tx({ id: "move", type: "transfer" })], clues, all, words);
    expect(rows.map((r) => [r.t.id, r.taken])).toEqual([["free", false], ["taken", true]]);
  });
});
