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
  package: null,
  packageAmount: null,
  packageUnit: null,
  packageCount: null,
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
  test("say what is left: only a category; food without an ingredient is settled", () => {
    expect(productState(row()).words).toBe("Needs a category");
    expect(productState(row({ category: "food" }))).toEqual({ state: "done", words: "Food" });
    expect(productState(row({ category: "household" }))).toEqual({ state: "done", words: "Household" });
    expect(productState(row({ category: "food", ingredientId: "milk", ingredientName: "Milk" })).words).toBe("Milk");
    expect(productState(row({ ignored: true })).words).toBe("Ignored");
  });

  test("send only what changed, an emptied field as null", () => {
    const before = row({ brand: "Dukat", package: "1 l" });
    expect(changedFields(before, { name: "MLIJEKO 1L", brand: "", barcode: "", category: "food", package: "1 l" })).toEqual({ brand: null, category: "food" });
    expect(changedFields(before, { name: "Milk", brand: "Dukat", barcode: null, category: null, package: "6x0,5L" })).toEqual({ name: "Milk", package: "6x0,5L" });
  });

  test("tell where a value came from", () => {
    expect(sourceWords("openfoodfacts")).toBe("from Open Food Facts");
    expect(factValue({ field: "category", value: "household", source: "manual", reference: null, createdAt: 1 })).toBe("Household");
    expect(factValue({ field: "package", value: "6 x 330 ml", source: "receipt", reference: "r1", createdAt: 1 })).toBe("6 x 330 ml");
    expect(factValue({ field: "brand", value: null, source: "manual", reference: null, createdAt: 1 })).toBe("cleared");
  });
});

describe("what a product lacks", () => {
  const p = { ignored: false, category: "food", ingredientId: null, brand: null, barcode: null, package: null };
  test("food without an ingredient: nice to know, like the rest", () => {
    expect(productMissing(p).map((m) => [m.key, m.needed])).toEqual([["ingredient", false], ["brand", false], ["barcode", false], ["package", false]]);
  });
  test("no category is needed; package size only matters for food and drink", () => {
    expect(productMissing({ ...p, category: null }).map((m) => m.key)).toEqual(["category", "brand", "barcode"]);
    expect(productMissing({ ...p, category: "household", brand: "Zewa", barcode: "1" })).toEqual([]);
  });
  test("an ignored product lacks nothing", () => {
    expect(productMissing({ ...p, ignored: true })).toEqual([]);
  });
});
