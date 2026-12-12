import { describe, expect, it, it as test } from "vitest";
import { changed, chosenSum, compare, droppedLines, fromJsonText, likeness, merged, mergeSources, pair, withTyped, type Column } from "./receiptCompare";

const item = (name: string, price: number, extra: Record<string, unknown> = {}) => ({ name, price, currency: "EUR", ...extra });

const local: Column = {
  key: "current",
  label: "local (qwen2.5vl:7b)",
  note: "current",
  raw: {
    merchant: "LIDL",
    date: "2026-12-09",
    total: 4.5,
    currency: "EUR",
    tax_id: null,
    unknown_key: "kept",
    items: [item("MLIJEKO 2.8%", 1.29), item("KRUH", 2.0), item("VRECICA", 0.1)],
    vat: [],
    discounts: [],
  },
};
const pro: Column = {
  key: "r2",
  label: "pro (gemini-2.5-pro)",
  note: "today",
  raw: {
    merchant: "Lidl Hrvatska d.o.o.",
    date: "2026-12-09",
    total: 4.5,
    currency: "EUR",
    tax_id: "66089976432",
    items: [item("Mlijeko 2,8%", 1.29), item("Jaja M 10", 1.11), item("Kruh", 2.1)],
    vat: [{ rate: 25, base: 3.6, amount: 0.9 }],
    discounts: [],
  },
};

describe("pairing lines", () => {
  it("pairs by price and name, and places a line only one reading has after its neighbour", () => {
    const rows = pair([local, pro], "items");
    expect(rows.map((r) => r.cells)).toEqual([
      [0, 0],
      [null, 1],
      [1, 2],
      [2, null],
    ]);
  });

  it("keeps the base's lines and leaves out what only another reading has", () => {
    const rows = pair([local, pro], "items");
    expect(rows.map((r) => r.pick)).toEqual([0, null, 0, 0]);
  });

  it("likens names despite case, accents and punctuation", () => {
    expect(likeness("MLIJEKO 2.8%", "Mlijeko 2,8%")).toBeGreaterThan(0.3);
    expect(likeness("Kruh", "Jaja M 10")).toBe(0);
    expect(likeness("Čokolada", "COKOLADA")).toBe(1);
  });

  it("pairs VAT rows by rate", () => {
    const other = { ...pro, raw: { ...pro.raw, vat: [{ rate: 5, amount: 0.1 }, { rate: 25, amount: 0.8 }] } };
    expect(pair([pro, other], "vat").map((r) => r.cells)).toEqual([
      [null, 0],
      [0, 1],
    ]);
  });
});

describe("comparing fields", () => {
  it("shows only fields some reading has, marks the ones that differ, and defaults to the base", () => {
    const cmp = compare([local, pro]);
    const field = (key: string) => cmp.fields.find((f) => f.key === key)!;
    expect(cmp.fields.map((f) => f.key)).not.toContain("website");
    expect(field("total").same).toBe(true);
    expect(field("merchant")).toMatchObject({ same: false, pick: 0 });
    // An empty base takes the first value.
    expect(field("tax_id")).toMatchObject({ values: [null, "66089976432"], pick: 1 });
  });
});

describe("merging", () => {
  it("takes each pick, keeps unknown keys, and maps lines to the base", () => {
    const cmp = compare([local, pro]);
    cmp.fields.find((f) => f.key === "merchant")!.pick = 1;
    cmp.items[1].pick = 1; // the eggs only the better model saw
    cmp.items[2].pick = 1; // its price for the bread
    cmp.items[3].pick = null; // the bag goes
    cmp.vat[0].pick = 1;
    const { reading, from } = merged(cmp);
    expect(reading.merchant).toBe("Lidl Hrvatska d.o.o.");
    expect(reading.tax_id).toBe("66089976432");
    expect(reading.unknown_key).toBe("kept");
    expect((reading.items as { name: string }[]).map((i) => i.name)).toEqual(["MLIJEKO 2.8%", "Jaja M 10", "Kruh"]);
    // The bread is still the base's line 1, so it keeps its match.
    expect(from).toEqual([0, null, 1]);
    expect(reading.vat).toEqual([{ rate: 25, base: 3.6, amount: 0.9 }]);
    expect(droppedLines(cmp)).toEqual([2]);
    expect(changed(cmp)).toBe(true);
    expect(chosenSum(cmp)).toEqual({ lines: 1.29 + 1.11 + 2.1, total: 4.5, agree: true });
  });

  it("is unchanged until something other than the base is picked", () => {
    const cmp = compare([local, pro]);
    cmp.fields.find((f) => f.key === "tax_id")!.pick = 0;
    expect(changed(cmp)).toBe(false);
    cmp.items[2].pick = 1;
    expect(changed(cmp)).toBe(true);
  });
});

describe("fixing the final by hand", () => {
  test("typed values replace the field; empty clears; numbers stay numbers", () => {
    expect(withTyped({ total: 1, receipt_number: null, city: "Zagreb" }, { total: "12,85", receipt_number: "4418", city: " " })).toEqual({ reading: { total: 12.85, receipt_number: "4418", city: null } });
    expect(withTyped({}, { total: "abc" })).toEqual({ error: "Total: “abc” is not a number" });
  });

  test("JSON text keeps each line on the base line it was", () => {
    const base = JSON.stringify({ items: [{ name: "KRUH", price: 1.29 }, { name: "JOGURT GRCKI 4OOG", price: 0.99 }, { name: "BANANE", price: 1.71 }] });
    const text = JSON.stringify({ items: [{ name: "JOGURT GRCKI 400G", price: 0.99 }, { name: "BANANE", price: 1.71 }, { name: "NEW", price: 2 }] });
    const out = fromJsonText(base, text);
    expect("from" in out && out.from).toEqual([1, 2, null]);
  });

  test("says what is wrong with the text", () => {
    expect(fromJsonText("{}", "{")).toMatchObject({ error: expect.stringContaining("Not JSON") });
    expect(fromJsonText("{}", "[]")).toEqual({ error: "The reading must be one JSON object" });
  });
});

describe("mergeSources", () => {
  it("says which model gave each group of a merged reading", () => {
    const raw = JSON.stringify({ base: "r1", groups: { date: { modelId: "flash", readingId: "r2" }, shop: { modelId: "flash", readingId: "r2" }, lines: { modelId: "gemma", readingId: "r1" } } });
    expect(mergeSources(raw)).toBe("Shop, date from flash; lines from gemma");
  });
  it("is null for anything else", () => {
    expect(mergeSources(null)).toBeNull();
    expect(mergeSources("not json")).toBeNull();
    expect(mergeSources("{}")).toBeNull();
  });
});
