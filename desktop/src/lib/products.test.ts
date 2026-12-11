import { describe, expect, test } from "vitest";
import type { ProductRow } from "./api";
import { changedFields, factValue, productMissing, productState, sourceWords } from "./products";

const row = (over: Partial<ProductRow> = {}): ProductRow => ({
  id: "p",
  storeId: "lidl",
  storeName: "Lidl",
  name: "MLIJEKO 1L",
  brand: null,
  barcode: null,
  category: null,
  packageGrams: null,
  ingredientId: null,
  ingredientName: null,
  linkSource: null,
  ignored: false,
  open: true,
  seen: 1,
  lastSeenAt: null,
  lastPrice: null,
  currency: null,
  ...over,
});

describe("products", () => {
  test("say what is left: a category, then an ingredient for food and drink only", () => {
    expect(productState(row()).words).toBe("Needs a category");
    expect(productState(row({ category: "food" }))).toEqual({ state: "waiting", words: "Needs an ingredient" });
    expect(productState(row({ category: "household" }))).toEqual({ state: "done", words: "Household" });
    expect(productState(row({ category: "food", ingredientId: "milk", ingredientName: "Milk" })).words).toBe("Milk");
    expect(productState(row({ ignored: true })).words).toBe("Ignored");
  });

  test("send only what changed, an emptied field as null", () => {
    const before = row({ brand: "Dukat", packageGrams: 1000 });
    expect(changedFields(before, { name: "MLIJEKO 1L", brand: "", barcode: "", category: "food", packageGrams: "1000" })).toEqual({ brand: null, category: "food" });
    expect(changedFields(before, { name: "Milk", brand: "Dukat", barcode: null, category: null, packageGrams: 500 })).toEqual({ name: "Milk", packageGrams: 500 });
  });

  test("tell where a value came from", () => {
    expect(sourceWords("openfoodfacts")).toBe("from Open Food Facts");
    expect(factValue({ field: "category", value: "household", source: "manual", reference: null, createdAt: 1 })).toBe("Household");
    expect(factValue({ field: "package_grams", value: "1000", source: "manual", reference: null, createdAt: 1 })).toBe("1000 g");
    expect(factValue({ field: "brand", value: null, source: "manual", reference: null, createdAt: 1 })).toBe("cleared");
  });
});

describe("what a product lacks", () => {
  const p = { ignored: false, category: "food", ingredientId: null, brand: null, barcode: null, packageGrams: null };
  test("food without an ingredient needs one; the rest is nice to know", () => {
    expect(productMissing(p).map((m) => [m.key, m.needed])).toEqual([["ingredient", true], ["brand", false], ["barcode", false], ["package", false]]);
  });
  test("no category is needed; package size only matters for food and drink", () => {
    expect(productMissing({ ...p, category: null }).map((m) => m.key)).toEqual(["category", "brand", "barcode"]);
    expect(productMissing({ ...p, category: "household", brand: "Zewa", barcode: "1" })).toEqual([]);
  });
  test("an ignored product lacks nothing", () => {
    expect(productMissing({ ...p, ignored: true })).toEqual([]);
  });
});
