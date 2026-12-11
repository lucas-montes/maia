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
  test("a day around when it was sent is fine", () => {
    expect(dateDoubt(reading(), sent, [])).toBeNull();
  });

  test("a misread year is caught, with the likely day", () => {
    expect(dateDoubt(reading({ date: "2607-12-03" }), sent, [])).toEqual({ why: "581 years after it was sent", fix: "2026-12-03" });
    expect(dateDoubt(reading({ date: "2016-12-03" }), sent, [])).toEqual({ why: "10 years before it was sent", fix: "2026-12-03" });
  });

  test("a failed check speaks when the day itself looks fine", () => {
    expect(dateDoubt(reading(), sent, [{ name: "date", status: "failed", detail: "no time" }])).toEqual({ why: "no time", fix: null });
  });

  test("no date at all", () => {
    expect(dateDoubt(reading({ date: "" }), sent, [])).toEqual({ why: "No date was read", fix: null });
  });
});

describe("the total beside the lines", () => {
  test("agree", () => {
    expect(totals(reading())).toEqual({ printed: 3, lines: 3, discounts: 0, difference: 0, agree: true });
  });

  test("a line short", () => {
    expect(totals(reading({ total: 3.54 }))).toMatchObject({ lines: 3, difference: 0.54, agree: false });
  });

  test("receipt-wide discounts come off the lines", () => {
    expect(totals(reading({ total: 2.5, discounts: [{ description: "Lidl Plus", amount: 0.5 }] }))).toMatchObject({ lines: 2.5, discounts: 0.5, agree: true });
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
