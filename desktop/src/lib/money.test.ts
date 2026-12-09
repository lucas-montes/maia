import { describe, expect, it } from "vitest";
import type { FinanceTransaction } from "./api";
import { balanceSeries, effect, flow, inOut, median, netEffect, parts, payeeOf, purposeOf, signed } from "./money";

const tx = (o: Partial<FinanceTransaction>): FinanceTransaction => ({
  id: "t",
  type: "expense",
  amount: 0,
  currencyCode: "EUR",
  amountBase: 10,
  rateUsed: 1,
  category: null,
  date: 0,
  note: null,
  receiptId: null,
  isDraft: false,
  accountId: "a",
  toAccountId: null,
  accountName: "A",
  toAccountName: null,
  trade: null,
  ...o,
});

describe("effects", () => {
  it("signs each kind for one account, as the server does", () => {
    expect(effect(tx({ type: "income" }), "a")).toBe(10);
    expect(effect(tx({ type: "expense" }), "a")).toBe(-10);
    expect(effect(tx({ type: "expense" }), "b")).toBe(0);
    const move = tx({ type: "transfer", toAccountId: "b" });
    expect([effect(move, "a"), effect(move, "b")]).toEqual([-10, 10]);
  });

  it("does not count a transfer between two accounts for all of them", () => {
    expect(netEffect(tx({ type: "transfer", toAccountId: "b" }))).toBe(0);
    expect(netEffect(tx({ type: "transfer" }))).toBe(-10);
    expect(netEffect(tx({ type: "transfer", accountId: null, toAccountId: "b" }))).toBe(10);
    expect(inOut([tx({ type: "income", amountBase: 50 }), tx({}), tx({ type: "transfer", toAccountId: "b" })])).toEqual({ in: 50, out: 10 });
  });

  it("works the balance back from today's", () => {
    const series = balanceSeries(
      [tx({ type: "income", amountBase: 100, date: 30 }), tx({ amountBase: 20, date: 70 }), tx({ accountId: "x", date: 50 })],
      [{ id: "a", balance: 500 }],
      0,
      100,
      10,
    );
    expect(series[0]).toEqual({ date: 0, value: 420 });
    expect(series.find((p) => p.date === 50)?.value).toBe(520);
    expect(series[series.length - 1]).toEqual({ date: 100, value: 500 });
  });
});

describe("who the money went to", () => {
  it("finds the name in the bank's wording", () => {
    expect(payeeOf("Prélèvement SFR - SFR - SFR Prlvt SEPA 99-NLIS1P-01 00332085")).toBe("SFR");
    expect(payeeOf("Virement émis VIR INST vers Trading 212 Market 36873033")).toBe("Trading 212 Market");
    expect(payeeOf("Virement émis VIR INST vers Dora Pavelic")).toBe("Dora Pavelic");
    expect(payeeOf("Virement émis WEB MONSIEUR MONTES LUCAS / Virement en votre faveur DE")).toBe("MONSIEUR MONTES LUCAS");
    expect(payeeOf("Card payment Corner Market")).toBe("Corner Market");
    expect(payeeOf("Intermarche")).toBe("Intermarche");
    expect(payeeOf("POLAR* NAHCROF")).toBe("POLAR* NAHCROF");
    expect(payeeOf(null)).toBe("");
  });

  it("prefers the category", () => {
    expect(purposeOf(tx({ category: "Rent", note: "Virement émis vers J" }))).toBe("Rent");
    expect(purposeOf(tx({ note: "Lidl" }))).toBe("Lidl");
    expect(purposeOf(tx({ type: "income" }))).toBe("Income");
  });

  it("adds up names whatever the case, and keeps the largest", () => {
    expect(parts([["SPAR", 5], ["Spar", 4], ["Lidl", 8], ["Rent", 20], ["Gym", 1]], 3)).toEqual([
      { name: "Rent", value: 20, others: false },
      { name: "SPAR", value: 9, others: false },
      { name: "2 others", value: 9, others: true },
    ]);
  });

  it("follows the money of some accounts, not between them", () => {
    const f = flow(
      [
        tx({ type: "income", amountBase: 100, category: "Salary" }),
        tx({ amountBase: 30, note: "Card payment Lidl" }),
        tx({ type: "transfer", amountBase: 40, toAccountId: "s", toAccountName: "Savings" }),
        tx({ type: "transfer", amountBase: 5, toAccountId: "b" }),
        tx({ amountBase: 99, date: 500 }),
      ],
      ["a", "b"],
      0,
      100,
      5,
    );
    expect(f.came).toEqual([{ name: "Salary", value: 100, others: false }]);
    expect(f.went.map((p) => p.name)).toEqual(["Savings", "Lidl"]);
    expect([f.cameTotal, f.wentTotal]).toEqual([100, 70]);
  });
});

describe("numbers", () => {
  it("has a middle", () => {
    expect(median([3, 1, 2])).toBe(2);
    expect(median([1, 2, 3, 4])).toBe(2.5);
    expect(median([])).toBeNull();
  });
  it("signs only what is not nothing", () => {
    expect(signed(794.4)).toBe("+794");
    expect(signed(-1007)).toBe(`−${(1007).toLocaleString()}`);
    expect(signed(0.3)).toBe("0");
  });
});
