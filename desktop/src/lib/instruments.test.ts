import { describe, expect, it } from "vitest";
import type { Position } from "./api";
import { held, label, mergeable, mergeLines, moneyText, perCurrency, tradeText, type InstrumentTrade } from "./instruments";

const position = (over: Partial<Position>): Position => ({
  accountId: "a",
  accountName: "Northline Securities",
  instrumentId: "i",
  symbol: "WRLD",
  name: null,
  isin: null,
  currencyCode: "EUR",
  quantity: 1,
  costBasis: 100,
  averagePrice: 100,
  realisedGain: 0,
  trades: 1,
  opening: null,
  income: [],
  ...over,
});

describe("held", () => {
  it("adds one instrument up over the accounts that hold it, per currency", () => {
    const sum = held([
      position({ quantity: 43, costBasis: 4235.8, income: [{ currencyCode: "EUR", amount: 2 }] }),
      position({ accountName: "Harbor Securities", quantity: 2, costBasis: 218, currencyCode: "USD", income: [{ currencyCode: "USD", amount: 1.5 }] }),
    ]);
    expect(sum.shares).toBe(45);
    expect(moneyText(sum.paid)).toBe("4,235.80 EUR + 218.00 USD");
    expect(moneyText(sum.income)).toBe("2.00 EUR + 1.50 USD");
    expect(sum.accounts).toEqual(["Northline Securities", "Harbor Securities"]);
  });

  it("says unknown when a cost is, and leaves a sold-out holding's cost out", () => {
    const sum = held([position({ costBasis: null }), position({ quantity: 0, costBasis: 0, currencyCode: "USD" })]);
    expect(moneyText(sum.paid)).toBe("unknown");
    expect(moneyText(held([]).income)).toBe("–");
  });
});

describe("perCurrency", () => {
  it("keeps the order the currencies come in", () => {
    expect([...perCurrency([["USD", 1], ["EUR", 2], ["USD", 3]])]).toEqual([["USD", 4], ["EUR", 2]]);
  });
});

describe("tradeText", () => {
  const trade: InstrumentTrade = {
    transactionId: "t",
    date: 0,
    side: "buy",
    symbol: "",
    quantity: 3,
    price: 455.6394,
    amount: 1366.92,
    currencyCode: "USD",
    accountId: "a",
    accountName: "Harbor Securities",
  };
  it("takes the instrument's ticker for a row printed with none", () => {
    expect(tradeText(trade, { symbol: "SPX" })).toBe("Bought 3 SPX at 455.64");
    expect(tradeText({ ...trade, side: "sell", price: null }, { symbol: null })).toBe("Sold 3 no ticker");
    expect(label({ symbol: null })).toBe("no ticker");
  });
});

describe("mergeLines", () => {
  it("says what moves and which keys the other takes", () => {
    const into = { id: "v", symbol: "VTI", isin: null, cusip: null, name: null, currencyCode: null, kind: "etf" as const, createdAt: 0, updatedAt: 0 };
    expect(mergeLines({ from: null, into, trades: 1, income: 2, aliases: 0, openings: 0, fills: ["isin", "cusip"] })).toEqual([
      "1 trade",
      "2 income lines",
      "No spellings",
      "No opening positions",
      "VTI takes the ISIN and the CUSIP",
    ]);
  });
});

describe("mergeable", () => {
  const i = (id: string, isin: string | null, cusip: string | null) => ({ id, symbol: id, isin, cusip, name: null, currencyCode: null, kind: "other" as const, createdAt: 0, updatedAt: 0 });
  it("never offers what a key says is another security", () => {
    expect(mergeable(i("voo", null, "922908363"), i("vuaa", "IE00BFMXXD54", null))).toBe(false);
    expect(mergeable(i("a", "US9229083632", null), i("b", "US4581401001", null))).toBe(false);
    expect(mergeable(i("a", null, "922908363"), i("a", null, "922908363"))).toBe(false);
  });
  it("offers the same security under another record", () => {
    expect(mergeable(i("voo", null, "922908363"), i("us", "US9229083632", null))).toBe(true);
    expect(mergeable(i("nvda", null, null), i("other", "IE00BK5BQT80", null))).toBe(true);
  });
});
