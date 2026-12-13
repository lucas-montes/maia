import { describe, expect, it } from "vitest";
import type { StatementLine } from "./api";
import { cashCheck, cashWhy, draftOf, linkLines, movedBy, noAmount, outsidePeriod, rowOf, withRow } from "./statementPage";

const line = (id: string, raw: [string, string, string] | null, postedAt = Date.UTC(2023, 8, 1)): StatementLine => ({
  id, sourceRef: null, postedAt, description: raw?.[2] ?? "", amount: 0, currencyCode: "USD", balanceAfter: null, categoryHint: null, lineKind: "trade",
  suggestedType: null, suggestedCategory: null, metadata: raw ? { raw, format: "pdf" } : null, status: "pending", transactionId: null, importError: null, duplicateOf: null,
});

describe("linkLines", () => {
  it("pairs each line with its row by date, action and words, then by date and action", () => {
    const rows = [
      { date: "2023-09-01", action: "DIVIDEND", description: "INTEL" },
      { date: "2023-09-25", action: "BOUGHT", description: "VANGUARD S&P 500 ETF" },
      { date: "2023-09-25", action: "BOUGHT", description: "VANGUARD" },
    ];
    const lines = [line("a", ["2023-09-25", "BOUGHT", "VANGUARD"]), line("b", ["2023-09-25", "bought", "something else"]), line("c", ["2023-09-01", "DIVIDEND", "INTEL"]), line("d", null)];
    expect([...linkLines(lines, rows)]).toEqual([["a", 2], ["c", 0], ["b", 1]]);
  });
});

describe("noAmount", () => {
  it("is a cash action read with no amount", () => {
    expect(noAmount({ action: "BOUGHT", quantity: 4 })).toBe(true);
    expect(noAmount({ action: "bought", debit: 1636.8 })).toBe(false);
    expect(noAmount({ action: "DIVIDEND", withheld: 3 })).toBe(false);
    expect(noAmount({ action: "REC", quantity: 4 })).toBe(false);
  });
});

describe("cashCheck", () => {
  it("works the start and the entries out against the end", () => {
    const moved = movedBy([{ credit: 520.42 }, { debit: 1636.8 }, { debit: 1.5 }]);
    expect(cashCheck(1204.5, 86.62, moved)).toEqual({ opening: 1204.5, closing: 86.62, moved: -1117.88, worksOut: 86.62, off: 0 });
    const off = cashCheck(1204.5, 86.62, 520.42)!;
    expect(off.off).toBe(1638.3);
    expect(cashWhy(off)).toMatch(/more cash/);
    expect(cashWhy(cashCheck(10, 20, 5)!)).toMatch(/less cash/);
    expect(cashCheck(null, 1, 0)).toBeNull();
  });
});

it("counts the entries dated outside the period", () => {
  const lines = [line("a", null, Date.UTC(2023, 7, 1)), line("b", null, Date.UTC(2023, 9, 1)), line("c", null, Date.UTC(2023, 8, 30))];
  expect(outsidePeriod(lines, "2023-08-01", "2023-09-30")).toBe(1);
  expect(outsidePeriod(lines, null, "2023-09-30")).toBe(0);
});

describe("the entry form", () => {
  it("shows a row and reads it back, keeping what it does not show", () => {
    const before = { date: "2023-09-25", action: "BOUGHT", symbol: "VOO", description: "VANGUARD", quantity: 4, price: 409.2, cusip: "922908363" };
    const draft = draftOf(before);
    expect(draft).toMatchObject({ date: "2023-09-25", quantity: "4", debit: "" });
    expect(rowOf({ ...draft, debit: "1,636.80" }, before)).toEqual({ row: { ...before, debit: 1636.8 } });
    expect(rowOf({ ...draft, debit: "-12,5" }, before)).toEqual({ row: { ...before, debit: 12.5 } });
    expect(rowOf({ ...draft, symbol: "" }, before)).toEqual({ row: { date: "2023-09-25", action: "BOUGHT", description: "VANGUARD", quantity: 4, price: 409.2, cusip: "922908363" } });
  });

  it("names the field that is wrong", () => {
    const draft = draftOf(null);
    expect(draft.action).toBe("FEE");
    expect(rowOf(draft, null)).toEqual({ error: "The date is not a day" });
    expect(rowOf({ ...draft, date: "2023-09-29", credit: "abc" }, null)).toEqual({ error: "Credit, cash in is not a number" });
  });

  it("replaces, adds or takes out a row", () => {
    const rows = [{ a: 1 }, { a: 2 }];
    expect(withRow(rows, 1, { a: 3 })).toEqual([{ a: 1 }, { a: 3 }]);
    expect(withRow(rows, null, { a: 3 })).toEqual([{ a: 1 }, { a: 2 }, { a: 3 }]);
    expect(withRow(rows, 0, null)).toEqual([{ a: 2 }]);
  });
});
