import type { ProductFact, ProductRow } from "./api";

/* What the Products pages say about a product, apart from drawing it. */

const CATEGORY_WORDS: Record<string, string> = { food: "Food", drink: "Drink", household: "Household", hygiene: "Hygiene", other: "Other" };

export function categoryWords(category: string | null): string {
  return category ? (CATEGORY_WORDS[category] ?? category) : "Not known";
}

/** Where a value came from, as the end of a sentence: "from a receipt". */
export function sourceWords(source: string): string {
  switch (source) {
    case "receipt":
      return "from a receipt";
    case "manual":
      return "by you";
    case "openfoodfacts":
      return "from Open Food Facts";
    case "ai":
      return "by the AI";
    default:
      return `from ${source}`;
  }
}

const FIELD_WORDS: Record<string, string> = { name: "Name", brand: "Brand", barcode: "Barcode", category: "Category", package_grams: "Package", merged: "Merged in" };

export function fieldWords(field: string): string {
  return FIELD_WORDS[field] ?? field.replace(/_/g, " ");
}

/** A fact's value as it reads: a category in words, a package in grams. */
export function factValue(f: ProductFact): string {
  if (f.value === null) return "cleared";
  if (f.field === "category") return categoryWords(f.value);
  if (f.field === "package_grams") return `${Number(f.value)} g`;
  return f.value;
}

/** What is left to do about a product, or what it is. */
export function productState(p: Pick<ProductRow, "ignored" | "category" | "ingredientId" | "ingredientName">): { state: "done" | "waiting"; words: string } {
  if (p.ignored) return { state: "done", words: "Ignored" };
  if (!p.category) return { state: "waiting", words: "Needs a category" };
  if ((p.category === "food" || p.category === "drink") && !p.ingredientId) return { state: "waiting", words: "Needs an ingredient" };
  if (p.ingredientId) return { state: "done", words: p.ingredientName ?? "Linked" };
  return { state: "done", words: categoryWords(p.category) };
}

/** The values a form sends: only the ones that changed, an empty one as null. */
export function changedFields(row: ProductRow, values: Record<string, string | number | null>): Record<string, string | number | null> {
  const before: Record<string, string | number | null> = {
    name: row.name,
    brand: row.brand,
    barcode: row.barcode,
    category: row.category,
    packageGrams: row.packageGrams,
  };
  const out: Record<string, string | number | null> = {};
  for (const [key, was] of Object.entries(before)) {
    const raw = values[key];
    const now = raw === "" || raw === undefined ? null : key === "packageGrams" && raw !== null ? Number(raw) : raw;
    if (now !== was) out[key] = now;
  }
  return out;
}

/** Something a product lacks: `needed` before its lines are settled (a
 *  category; an ingredient for food and drink), otherwise nice to know. */
export interface Missing {
  key: "category" | "ingredient" | "brand" | "barcode" | "package";
  words: string;
  needed: boolean;
}

export const MISSING_WORDS: [Missing["key"], string][] = [
  ["category", "category"],
  ["ingredient", "ingredient"],
  ["brand", "brand"],
  ["barcode", "barcode"],
  ["package", "package size"],
];

/** What a product still lacks; nothing for an ignored one. */
export function productMissing(p: Pick<ProductRow, "ignored" | "category" | "ingredientId" | "brand" | "barcode" | "packageGrams">): Missing[] {
  if (p.ignored) return [];
  const food = p.category === "food" || p.category === "drink";
  const lacks: Record<Missing["key"], boolean> = {
    category: !p.category,
    ingredient: food && !p.ingredientId,
    brand: !p.brand,
    barcode: !p.barcode,
    package: food && p.packageGrams === null,
  };
  return MISSING_WORDS.filter(([key]) => lacks[key]).map(([key, words]) => ({ key, words, needed: key === "category" || key === "ingredient" }));
}
