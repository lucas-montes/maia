import { describe, expect, it } from "vitest";
import {
  confidenceWords,
  coverageRows,
  decidedWords,
  draftValues,
  fromWords,
  kindWords,
  listPath,
  proposalWords,
  targetAddress,
  type Suggestion,
} from "./suggestions";

function suggestion(over: Partial<Suggestion>): Suggestion {
  return {
    id: "s",
    kind: "product.brand",
    targetTable: "products",
    targetId: "p",
    targetLabel: "MLIJEKO 1L · Lidl",
    value: { value: "Dukat" },
    valueLabel: null,
    confidence: 0.9,
    reason: null,
    origin: "model",
    model: "gemma3:4b",
    state: "open",
    runId: null,
    createdAt: 1,
    decidedAt: null,
    ...over,
  };
}

describe("suggestions", () => {
  it("says what each kind proposes", () => {
    expect(proposalWords(suggestion({}))).toBe("Dukat");
    expect(proposalWords(suggestion({ kind: "product.ingredient", value: { ingredientId: "milk" }, valueLabel: "Milk" }))).toBe("Milk");
    expect(proposalWords(suggestion({ kind: "product.ingredient", value: { ingredientId: "milk" } }))).toBe("milk");
    expect(proposalWords(suggestion({ kind: "product.new_ingredient", value: { value: "Hazelnut spread" } }))).toBe("New: Hazelnut spread");
    expect(proposalWords(suggestion({ kind: "receipt.transaction", targetTable: "receipts", value: { transactionId: "t" }, valueLabel: "2026-09-01 · LIDL · 2.00 EUR" }))).toBe("2026-09-01 · LIDL · 2.00 EUR");
    expect(kindWords("receipt.transaction")).toBe("Payment");
    expect(kindWords("something.new")).toBe("something.new");
  });

  it("names where it came from and how sure it is", () => {
    expect(fromWords(suggestion({}))).toBe("Model · gemma3:4b");
    expect(fromWords(suggestion({ origin: "openfoodfacts", model: null }))).toBe("Open Food Facts");
    expect(confidenceWords(0.875)).toBe("88%");
    expect(confidenceWords(null)).toBe("");
  });

  it("opens what it is about", () => {
    expect(targetAddress(suggestion({}))).toEqual({ view: "products", item: "p" });
    expect(targetAddress(suggestion({ targetTable: "receipts", targetId: "r" }))).toEqual({ view: "receipts", item: "r" });
    expect(targetAddress(suggestion({ targetTable: "stores" }))).toBeNull();
  });

  it("asks for open ones unless told", () => {
    expect(listPath({ page: 1, perPage: 50 })).toBe("/suggestions?state=open&page=1&perPage=50");
    expect(listPath({ kind: "product.brand", origin: "model", state: "all", page: 2, perPage: 25 })).toBe(
      "/suggestions?kind=product.brand&origin=model&state=all&page=2&perPage=25",
    );
  });

  it("shows how far matching has got and what was made of it", () => {
    const rows = coverageRows({
      products: 4,
      foodProducts: 3,
      linked: 1,
      withCategory: 3,
      withPackage: 2,
      foodLines: 3,
      foodLinesPriced: 2,
      receipts: 2,
      receiptsWithoutTransaction: 1,
    });
    expect(rows[0]).toEqual(["Food products linked to an ingredient", "33%", "1 of 3"]);
    expect(rows[3]).toEqual(["Food and drink lines priced", "67%", "2 of 3"]);
    expect(rows[4]).toEqual(["Read receipts without a payment", "1", "of 2"]);
    expect(coverageRows({ products: 0, foodProducts: 0, linked: 0, withCategory: 0, withPackage: 0, foodLines: 0, foodLinesPriced: 0, receipts: 0, receiptsWithoutTransaction: 0 })[0][1]).toBe("100%");
    expect(decidedWords({ kind: "product.brand", origin: "model", model: "gemma", accepted: 3, rejected: 1 })).toBe("3 of 4 accepted");
  });

  it("fills the ingredient form from a new ingredient and its draft", () => {
    expect(draftValues(suggestion({ kind: "product.new_ingredient", value: { value: "Bread" } }))).toMatchObject({ name: "Bread", calories: null, barcode: null });
    const values = draftValues(
      suggestion({
        kind: "product.new_ingredient",
        value: {
          value: "Hazelnut spread",
          draft: {
            name: "Nutella Plant-Based",
            brand: "Ferrero",
            barcode: "8000500426494",
            caloriesPer100g: 534,
            proteinPer100g: 5,
            carbsPer100g: 60,
            fatPer100g: 29,
            sodiumPer100g: 0.1,
            fiberPer100g: null,
            sugarPer100g: 50,
          },
        },
      }),
    );
    expect(values).toMatchObject({ name: "Hazelnut spread", brand: "Ferrero", barcode: "8000500426494", calories: 534, fiber: null, sugar: 50 });
  });
});
