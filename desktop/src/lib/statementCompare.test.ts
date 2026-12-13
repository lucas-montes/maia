import { describe, expect, it } from "vitest";
import type { StatementReading } from "./api";
import { cash, columnsOf, compare, describe as words, merged, net, pickColumn, wholeColumn } from "./statementCompare";

const row = (date: string, action: string, extra: Record<string, unknown>) => ({ date, action, description: action, ...extra });
const bought = (price: number) => row("2022-06-15", "BOUGHT", { symbol: "INTC", quantity: 20, price, debit: 773.97 });
const dividend = row("2022-06-01", "DIVIDEND", { symbol: "INTC", credit: 25.55, withheld: 3.83 });
const interest = row("2022-06-16", "INTEREST", { credit: 0.04 });

const reading = (id: string, model: string, transactions: unknown[], over: Partial<StatementReading> = {}): StatementReading => ({
  id,
  runId: id,
  position: 0,
  cause: "import",
  modelId: model,
  model: `${model}-vl`,
  outcome: "ok",
  error: null,
  durationMs: 1,
  inputTokens: null,
  outputTokens: null,
  createdAt: 0,
  checks: [],
  parsed: { transactions },
  ...over,
});

const readings = [
  reading("b", "better", [dividend, bought(38.6985), interest], { cause: "escalate" }),
  reading("a", "local", [dividend, bought(38.7)], { checks: ["PDF totals do not reconcile"] }),
  reading("c", "router", [dividend, bought(38.7)]),
  reading("x", "broken", [], { outcome: "timeout", parsed: null, checks: null }),
];

it("counts a row with its empty fields spelled out as the same", () => {
  const final = { id: "final", label: "Final", note: "", current: true, checks: [], rows: [{ date: "2023-09-25", action: "BOUGHT", debit: null, section: null, quantity: 1 }], rawText: null, inputText: null };
  const model = { ...final, id: "m", current: false, rows: [{ quantity: 1, action: "BOUGHT", date: "2023-09-25" }] };
  expect(compare([final, model]).rows.map((r) => r.same)).toEqual([true]);
});

describe("statement readings side by side", () => {
  it("puts the staged reading first and shows each distinct answer once", () => {
    const cols = columnsOf(readings, "a", () => "today");
    expect(cols.map((c) => c.id)).toEqual(["a", "b"]);
    expect(cols[0]).toMatchObject({ current: true, note: "staged, today", checks: ["PDF totals do not reconcile"] });
    expect(cols[1].note).toBe("today, better model");
  });

  it("pairs rows by date, action and amount, and keeps the staged reading's rows", () => {
    const cmp = compare(columnsOf(readings, "a", () => ""));
    expect(cmp.rows.map((r) => r.cells)).toEqual([
      [0, 0],
      [1, 1],
      [null, 2],
    ]);
    expect(cmp.rows.map((r) => r.pick)).toEqual([0, 0, null]);
    expect(cmp.rows.map((r) => r.same)).toEqual([true, false, false]);
  });

  it("merges row by row and works out the cash as it goes", () => {
    const cmp = compare(columnsOf(readings, "a", () => ""));
    // 4,987.44 − 773.97 + 21.72 + 0.04 = 4,235.23, with the interest only the better model saw.
    expect(cash(cmp, 4987.44, 4235.23).off).toBeCloseTo(-0.04);
    cmp.rows[2].pick = 1;
    expect(cash(cmp, 4987.44, 4235.23).off).toBe(0);
    expect(merged(cmp).map((r) => r.action)).toEqual(["DIVIDEND", "BOUGHT", "INTEREST"]);
    expect(wholeColumn(cmp)).toBeNull();
    pickColumn(cmp, 1);
    expect(wholeColumn(cmp)).toBe(1);
    expect(merged(cmp)).toEqual([dividend, bought(38.6985), interest]);
  });

  it("without a staged reading among them, every row starts from the first that has it", () => {
    const cmp = compare(columnsOf(readings, "merged", () => ""));
    expect(cmp.columns.map((c) => c.id)).toEqual(["b", "a"]);
    expect(cmp.rows.map((r) => r.pick)).toEqual([0, 0, 0]);
  });

  it("says what a row moves", () => {
    expect(net(dividend)).toBeCloseTo(21.72);
    expect(words(dividend)).toBe("2022-06-01 DIVIDEND INTC: +21.72 (−3.83 tax)");
    expect(words(bought(38.6985))).toBe("2022-06-15 BOUGHT INTC 20 × 38.6985: −773.97");
  });
});
