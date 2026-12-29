import { describe, expect, it } from "vitest";
import { changeSentence, fieldRows, fieldWords, itemAddress, kindPrefix, kindWords, undoWords, whenWords, whereWords, whoWords, type HistoryEntry } from "./history";

function entry(over: Partial<HistoryEntry>): HistoryEntry {
  return {
    seq: 1,
    id: "e1",
    at: 0,
    kind: "product.changed",
    class: "change",
    subjectTable: "products",
    subjectId: "p",
    subjectLabel: "MLIJEKO 1L",
    actorKind: "user",
    actor: null,
    runId: null,
    suggestionId: null,
    before: null,
    after: null,
    data: null,
    undoneAt: null,
    otherTable: null,
    otherId: null,
    otherLabel: null,
    undo: null,
    ...over,
  };
}

describe("changeSentence", () => {
  it("says what a receipt's matching did, with the other item's name", () => {
    const e = entry({ kind: "receipt.effect", subjectTable: "receipts", data: { effect: "store_resolved", targetTable: "stores", targetId: "s" }, otherLabel: "Lidl" });
    expect(changeSentence(e)).toBe("Put on store Lidl");
  });

  it("names the ingredient a product was linked to or taken off", () => {
    expect(changeSentence(entry({ kind: "product.linked", otherLabel: "Milk" }))).toBe("Linked to the ingredient “Milk”");
    expect(changeSentence(entry({ kind: "product.unlinked" }))).toBe("Taken off the ingredient");
  });

  it("shows an id by its item's name, and leaves out ids it cannot name", () => {
    const e = entry({ kind: "receipt.effect", before: { existed: false }, after: { ingredientId: "i", storeId: "s", price: 1.09 }, otherId: "i", otherLabel: "Milk" });
    expect(fieldRows(e)).toEqual([
      { field: "ingredient", before: "", after: "Milk" },
      { field: "price", before: "", after: "1.09" },
    ]);
  });

  it("lists the fields a change touched, leaving out those that stayed", () => {
    const e = entry({ before: { name: "A", brand: "X" }, after: { name: "B", brand: "X" } });
    expect(changeSentence(e)).toBe("Changed name");
    expect(fieldRows(e)).toEqual([{ field: "name", before: "A", after: "B" }]);
  });

  it("says how a reading ended", () => {
    expect(changeSentence(entry({ kind: "receipt.read", class: "signal", data: { passes: true } }))).toBe("Reading ended: it passes the checks");
    expect(changeSentence(entry({ kind: "statement.read", class: "signal", data: { state: "needs_review", passes: false } }))).toBe("Reading ended: needs review");
  });
});

describe("who and where", () => {
  it("names the model, and says a change came from the phone", () => {
    expect(whoWords(entry({ actorKind: "model", actor: "gemma3:4b" }))).toBe("gemma3:4b");
    expect(whoWords(entry({ actorKind: "rule" }))).toBe("Rule");
    expect(whereWords(entry({ data: { from: "phone" } }))).toBe("on the phone");
    expect(whereWords(entry({}))).toBe("");
  });
});

describe("the rest", () => {
  it("turns field names into words", () => {
    expect(fieldWords("caloriesPer100g")).toBe("calories per 100g");
    expect(fieldWords("ingredientId")).toBe("ingredient");
    expect(fieldWords("package_grams")).toBe("package grams");
  });

  it("opens items that have a page", () => {
    expect(itemAddress("products", "p")).toEqual({ view: "products", item: "p" });
    expect(itemAddress("document_reads", "h")).toBeNull();
  });

  it("filters kinds by the item they are about", () => {
    expect(kindPrefix("products")).toBe("product.");
    expect(kindPrefix("bank_statements")).toBe("statement.");
    expect(kindWords("product.line_linked")).toBe("Product: a receipt line put on it");
    expect(kindWords("file.appeared")).toBe("File: appeared");
  });

  it("says what Undo does before it is pressed", () => {
    expect(undoWords(entry({ kind: "receipt.effect", data: { effect: "transaction_linked" } }))).toMatch(/^Unlinks the receipt/);
    expect(undoWords(entry({ kind: "product.linked" }))).toMatch(/^Takes the product off/);
  });

  it("says when, by today and yesterday", () => {
    const now = new Date(2026, 11, 29, 18).getTime();
    expect(whenWords(new Date(2026, 11, 29, 9, 5).getTime(), now)).toMatch(/^Today /);
    expect(whenWords(new Date(2026, 11, 28, 9, 5).getTime(), now)).toMatch(/^Yesterday /);
    expect(whenWords(new Date(2025, 0, 3).getTime(), now)).toMatch(/2025/);
  });
});
