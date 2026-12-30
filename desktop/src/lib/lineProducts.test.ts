import { describe, expect, it } from "vitest";
import type { ProductRow } from "./api";
import { CREATE, likelyIngredient, lineProductItems } from "./lineProducts";

const product = (id: string, name: string, seen: number, over: Partial<ProductRow> = {}): ProductRow => ({
  id, storeId: "lidl", storeName: "Lidl", name, brand: null, barcode: null, category: null, package: null, packageAmount: null, packageUnit: null, packageCount: null,
  ingredientId: null, ingredientName: null, linkSource: null, ignored: false, open: false, seen, lastSeenAt: null, lastPrice: null, currency: null, ...over,
});

describe("what a line's field offers", () => {
  const shop = [product("y1", "Yogurt plain 180g", 6, { brand: "Dukat" }), product("y2", "Greek yogurt", 2), product("b", "Bread", 9), product("x", "Yogurt old", 1, { ignored: true })];
  const line = { name: "JOGURT VOĆNI 150G", productCandidates: [{ id: "y2", name: "Greek yogurt", brand: null, score: 1, seen: 2 }] };

  it("offers the likely products before anything is typed, then creating it as printed", () => {
    expect(lineProductItems(line, shop, "", "Lidl").map((i) => [i.id, i.title])).toEqual([
      ["y2", "Greek yogurt"],
      [CREATE, "Create product “JOGURT VOĆNI 150G”"],
    ]);
  });

  it("finds the shop's products by the words typed, most seen first, and creates what was typed", () => {
    const items = lineProductItems(line, shop, "yogurt", "Lidl");
    expect(items.map((i) => i.id)).toEqual(["y1", "y2", CREATE]);
    expect(items[0].detail).toBe("Dukat · seen 6×");
    expect(items[2]).toMatchObject({ title: "Create product “yogurt”", detail: "new product of Lidl", action: true });
  });
});

describe("the likely ingredient of a line", () => {
  const candidates = [
    { id: "milk", name: "Milk", brand: null, score: 1, learned: false },
    { id: "oat", name: "Oat drink", brand: null, score: 0.3, learned: false },
  ];
  it("is the one the server picked, among the candidates", () => {
    expect(likelyIngredient({ candidates, likely: "milk" })?.name).toBe("Milk");
    expect(likelyIngredient({ candidates, likely: "oat" })?.name).toBe("Oat drink");
  });
  it("is none when the server picked none, or one the line does not hold", () => {
    expect(likelyIngredient({ candidates, likely: null })).toBeNull();
    expect(likelyIngredient({ candidates })).toBeNull();
    expect(likelyIngredient({ candidates, likely: "gone" })).toBeNull();
  });
});
