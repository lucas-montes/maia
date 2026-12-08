import { describe, expect, test } from "vitest";
import { correctionOf, draftOf, emptyLine, parseNumber, sums } from "./receiptEdit";

const stored = JSON.stringify({
  merchant: "LIDL", brand: null, tax_id: "1", tax_id_kind: "oib", address: "Ulica 1",
  date: "2026-11-01T10:00:00", total: 5.49, currency: "EUR", payment_method: "card",
  vat: [{ rate: 25, base: 1, amount: 0.25 }], discounts: [{ description: "Plus", amount: 0.5 }],
  items: [
    { name: "BANANE", quantity: 1.234, unit: "kg", unit_price: 1.29, price: 1.59, code: "77", kind: "product", currency: "EUR" },
    { name: "MLIJEKO", price: 4.9, currency: "EUR" },
  ],
});

function sent(change: (d: ReturnType<typeof draftOf>) => void) {
  const d = draftOf(stored);
  change(d);
  const out = correctionOf(stored, d);
  if ("error" in out) throw new Error(out.error);
  return out.correction;
}

describe("correcting a reading", () => {
  test("numbers may be typed with a comma", () => {
    expect([parseNumber("1,59"), parseNumber(" 2.5 "), parseNumber("")]).toEqual([1.59, 2.5, null]);
    expect(parseNumber("1.234,5")).toBeNaN();
    expect(parseNumber("abc")).toBeNaN();
  });

  test("fields the form does not show are carried over", () => {
    const c = sent((d) => (d.total = "5,99"));
    expect(c.base).toBe(stored);
    expect(c.reading).toMatchObject({ total: 5.99, address: "Ulica 1", date: "2026-11-01T10:00:00", vat: [{ rate: 25 }] });
    expect((c.reading.items as { code: string }[])[0].code).toBe("77");
  });

  test("a corrected day keeps the time", () => {
    expect(sent((d) => (d.day = "2026-10-31")).reading.date).toBe("2026-10-31T10:00:00");
  });

  test("removed and added lines say where the others came from", () => {
    const c = sent((d) => {
      d.lines.shift();
      d.lines.push({ ...emptyLine(), name: "KRUH", price: "1" });
    });
    expect(c.from).toEqual([1, null]);
    expect(c.reading.items).toMatchObject([{ name: "MLIJEKO" }, { name: "KRUH", price: 1, currency: "EUR" }]);
  });

  test("the lines follow a corrected currency", () => {
    expect(sent((d) => (d.currency = "chf")).reading).toMatchObject({ currency: "CHF", items: [{ currency: "CHF" }, { currency: "CHF" }] });
  });

  test("problems name the line", () => {
    const d = draftOf(stored);
    d.lines[1].price = "x";
    d.total = "";
    expect(correctionOf(stored, d)).toEqual({ error: "Total is missing · MLIJEKO, price: “x” is not a number" });
  });

  test("the running sum takes discounts off", () => {
    const d = draftOf(stored);
    expect(sums(d).lines).toBeCloseTo(5.99);
    expect(sums(d).agree).toBe(false);
    d.total = "5.99";
    expect(sums(d).agree).toBe(true);
  });
});
