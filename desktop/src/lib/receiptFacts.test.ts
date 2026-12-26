import { describe, expect, test } from "vitest";
import type { StoreDetails } from "./api";
import { dateDoubt, paidWith, storeEnrichment, totals } from "./receiptFacts";
import { readReading } from "./receiptReading";

const reading = (over: Record<string, unknown> = {}) =>
  readReading(JSON.stringify({ merchant: "LIDL HRVATSKA d.o.o. k.d.", date: "2026-12-03T18:42", total: 3, currency: "EUR", items: [{ name: "A", price: 1, currency: "EUR" }, { name: "B", price: 2, currency: "EUR" }], ...over }))!;

const store = (over: Partial<StoreDetails> = {}): StoreDetails => ({
  id: "s1", name: "Lidl Hrvatska", brand: "Lidl", legalName: null, country: "HR", taxId: "1", taxIdKind: "oib", vatNumber: null,
  address: null, city: null, postcode: null, website: null, detailsSource: null, ...over,
});

const sent = Date.UTC(2026, 11, 4, 8);

describe("what the receipt could add to its shop", () => {
  test("only what the shop lacks and the reading has", () => {
    const r = reading({ address: "Ilica 242", city: "Zagreb", country: "FR", tax_id: "2" });
    expect(storeEnrichment(store(), r).map((e) => e.key)).toEqual(["legalName", "address", "city"]);
  });

  test("a tax number brings its kind", () => {
    const r = reading({ tax_id: "66089976432", tax_id_kind: "oib" });
    expect(storeEnrichment(store({ taxId: null, taxIdKind: null }), r).map((e) => e.key)).toEqual(["legalName", "taxId", "taxIdKind"]);
  });
});

describe("a date that looks wrong", () => {
  const issue = (detail: string) => [{ code: "date", severity: "wrong" as const, detail }];
  test("is what the server says it is, whatever its age", () => {
    expect(dateDoubt(reading(), sent, [])).toBeNull();
    expect(dateDoubt(reading({ date: "2016-12-03" }), sent, [])).toBeNull();
  });

  test("a misread year comes with the likely day", () => {
    expect(dateDoubt(reading({ date: "2607-12-03" }), sent, issue("2607-12-03 is in the future"))).toEqual({ why: "2607-12-03 is in the future", fix: "2026-12-03" });
  });

  test("no date at all", () => {
    expect(dateDoubt(reading({ date: "" }), sent, issue(""))).toEqual({ why: "No date was read", fix: null });
  });
});

describe("the total beside the lines", () => {
  test("agree", () => {
    expect(totals(reading())).toEqual({ printed: 3, lines: 3, discounts: 0, lineDiscounts: 0, repeated: 0, beforeDiscounts: 3, savings: 0, included: false, difference: 0, agree: true });
  });

  test("a line short", () => {
    expect(totals(reading({ total: 3.54 }))).toMatchObject({ lines: 3, difference: 0.54, agree: false });
  });

  test("receipt-wide discounts come off the lines", () => {
    expect(totals(reading({ total: 2.5, discounts: [{ description: "Lidl Plus", amount: 0.5 }] }))).toMatchObject({ lines: 2.5, discounts: 0.5, agree: true });
  });

  test("discounts already in the lines are not taken off twice", () => {
    expect(totals(reading({ discounts: [{ description: "Lidl Plus", amount: 0.5 }] }))).toMatchObject({ lines: 3, included: true, difference: 0, agree: true });
  });

  test("a line's own discount comes before its price, and listed again it is not counted twice", () => {
    // As a Konzum reading: each POPUST on its line, again among the receipt's discounts, and twice as a total.
    const r = reading({
      total: 2.2,
      items: [
        { name: "A", price: 1, discount: 0.8, currency: "EUR" },
        { name: "B", price: 1.2, discount: 0.3, currency: "EUR" },
      ],
      discounts: [
        { description: "POPUST", amount: 0.8 },
        { description: "POPUST", amount: 0.3 },
        { description: "Popust", amount: 1.1 },
        { description: "Ukupan popust", amount: 1.1 },
      ],
    });
    expect(totals(r)).toEqual({ printed: 2.2, lines: 2.2, discounts: 0, lineDiscounts: 1.1, repeated: 3.3, beforeDiscounts: 3.3, savings: 1.1, included: false, difference: 0, agree: true });
  });

  test("a line's discount and a receipt-wide one add up", () => {
    const r = reading({ total: 2, items: [{ name: "A", price: 1, discount: 0.5, currency: "EUR" }, { name: "B", price: 2, currency: "EUR" }], discounts: [{ description: "Lidl Plus", amount: 1 }] });
    expect(totals(r)).toMatchObject({ discounts: 1, lineDiscounts: 0.5, repeated: 0, beforeDiscounts: 3.5, savings: 1.5, lines: 2, agree: true });
  });

  test("a receipt-wide discount equal to a line's is kept when the total says so", () => {
    const r = reading({ total: 2.5, items: [{ name: "A", price: 1, discount: 0.5, currency: "EUR" }, { name: "B", price: 2, currency: "EUR" }], discounts: [{ description: "Lidl Plus", amount: 0.5 }] });
    expect(totals(r)).toMatchObject({ discounts: 0.5, repeated: 0, lines: 2.5, savings: 1, agree: true });
  });

  test("no total read", () => {
    expect(totals(reading({ total: null }))).toMatchObject({ printed: null, difference: null, agree: false });
  });
});

test("how it was paid", () => {
  expect(paidWith(reading({ payment_method: "card", card_last4: "6510" }))).toBe("Card ·6510");
  expect(paidWith(reading({ payment_method: "cash" }))).toBe("Cash");
  expect(paidWith(reading())).toBe("");
});
