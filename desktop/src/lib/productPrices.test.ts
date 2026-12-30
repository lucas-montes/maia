import { describe, expect, it } from "vitest";
import type { LinePrice } from "./api";
import { basisWords, cheapestLine, latestLine, lineHistory } from "./productPrices";

const line = (seenAt: number, value: number, basis: LinePrice["basis"] = "per100g", currency = "EUR"): LinePrice => ({
  receiptId: `r${seenAt}`,
  seenAt,
  storeId: "s",
  currency,
  basis,
  value,
});

describe("product prices", () => {
  it("reads what a price is per", () => {
    expect([basisWords("per100g"), basisWords("perLitre"), basisWords("perItem")]).toEqual(["100 g", "l", "item"]);
  });

  it("takes the latest line, and nothing from no lines", () => {
    expect(latestLine([line(1, 2), line(5, 3)])?.value).toBe(3);
    expect(latestLine([])).toBeNull();
  });

  it("compares only lines like the latest one, since a time", () => {
    const prices = [line(1, 0.5), line(2, 1.5, "perItem"), line(3, 0.8, "per100g", "HRK"), line(4, 0.9), line(6, 1.1)];
    expect(lineHistory(prices, 2)).toEqual([
      { date: 4, value: 0.9 },
      { date: 6, value: 1.1 },
    ]);
    expect(cheapestLine(prices, 0)?.seenAt).toBe(1);
    expect(cheapestLine(prices, 5)?.seenAt).toBe(6);
    expect(cheapestLine(prices, 7)).toBeNull();
  });

  it("prefers the later of two cheapest", () => {
    expect(cheapestLine([line(1, 1), line(2, 1)], 0)?.seenAt).toBe(2);
  });
});
