/* Suggestions as the server keeps them (`/suggestions`, the server's
   `src/suggestions.rs`): what a matcher proposes, in words; what matching has
   left (`maia_read::suggestions`); and the ingredient form's values for a
   new ingredient. */

import type { Address } from "./address";

export interface IngredientDraft {
  name: string;
  brand: string | null;
  barcode: string;
  caloriesPer100g: number;
  proteinPer100g: number;
  carbsPer100g: number;
  fatPer100g: number;
  sodiumPer100g: number | null;
  fiberPer100g: number | null;
  sugarPer100g: number | null;
}

export interface Suggestion {
  id: string;
  kind: string;
  targetTable: string;
  targetId: string;
  /** "MLIJEKO 1L · Lidl", a receipt's shop. */
  targetLabel: string | null;
  value: { value?: string; ingredientId?: string; transactionId?: string; draft?: IngredientDraft };
  /** What the value names: an ingredient, a transaction. */
  valueLabel: string | null;
  confidence: number | null;
  reason: string | null;
  origin: string;
  model: string | null;
  state: "open" | "accepted" | "rejected" | "stale";
  runId: string | null;
  createdAt: number;
  decidedAt: number | null;
}

export interface SuggestionPage {
  total: number;
  page: number;
  perPage: number;
  rows: Suggestion[];
  kinds: string[];
  /** Open ones by kind. */
  open: Record<string, number>;
}

export interface SuggestionFilter {
  kind?: string;
  origin?: string;
  state?: string;
  page: number;
  perPage: number;
}

export interface Coverage {
  products: number;
  foodProducts: number;
  linked: number;
  withCategory: number;
  withPackage: number;
  foodLines: number;
  foodLinesPriced: number;
  receipts: number;
  receiptsWithoutTransaction: number;
}

export interface Decided {
  kind: string;
  origin: string;
  model: string | null;
  accepted: number;
  rejected: number;
}

export interface SuggestionCounts {
  open: { total: number; products: number; receipts: number };
  coverage: Coverage;
  decided: Decided[];
}

/** What `POST /suggestions/decide` answers. */
export interface Decisions {
  accepted: number;
  rejected: number;
  refused: { id: string; status: number; message: string }[];
  priced: number;
}

export const NEW_INGREDIENT = "product.new_ingredient";

export const KINDS: [string, string][] = [
  ["product.ingredient", "Ingredient"],
  [NEW_INGREDIENT, "New ingredient"],
  ["product.name", "Name"],
  ["product.brand", "Brand"],
  ["product.barcode", "Barcode"],
  ["product.category", "Category"],
  ["product.package", "Package"],
  ["receipt.transaction", "Payment"],
];

export const ORIGINS: [string, string][] = [
  ["rule", "Rule"],
  ["likeness", "Likeness"],
  ["model", "Model"],
  ["openfoodfacts", "Open Food Facts"],
];

const words = (list: [string, string][], key: string): string => list.find(([k]) => k === key)?.[1] ?? key;

export const kindWords = (kind: string): string => words(KINDS, kind);
export const originWords = (origin: string): string => words(ORIGINS, origin);

/** "Rule", "Model · gemma3:4b". */
export function fromWords(s: Pick<Suggestion, "origin" | "model">): string {
  return s.model ? `${originWords(s.origin)} · ${s.model}` : originWords(s.origin);
}

/** What it proposes: "Milk", "New: Hazelnut spread", "Dukat", a transaction. */
export function proposalWords(s: Pick<Suggestion, "kind" | "value" | "valueLabel">): string {
  if (s.kind === NEW_INGREDIENT) return `New: ${s.value.value ?? ""}`;
  if (s.kind === "product.ingredient") return s.valueLabel ?? s.value.ingredientId ?? "";
  if (s.kind === "receipt.transaction") return s.valueLabel ?? s.value.transactionId ?? "";
  return s.value.value ?? "";
}

/** "90%", or nothing when the matcher gave none. */
export function confidenceWords(c: number | null): string {
  return c === null ? "" : `${Math.round(c * 100)}%`;
}

/** The page of what it is about. */
export function targetAddress(s: Pick<Suggestion, "targetTable" | "targetId">): Address | null {
  if (s.targetTable === "products") return { view: "products", item: s.targetId };
  if (s.targetTable === "receipts") return { view: "receipts", item: s.targetId };
  return null;
}

/** `GET /suggestions?…` for [f]. */
export function listPath(f: SuggestionFilter): string {
  const q = new URLSearchParams();
  if (f.kind) q.set("kind", f.kind);
  if (f.origin) q.set("origin", f.origin);
  q.set("state", f.state || "open");
  q.set("page", String(f.page));
  q.set("perPage", String(f.perPage));
  return `/suggestions?${q.toString()}`;
}

/** A whole percent of `part` in `whole`; all of nothing is 100. */
export function percent(part: number, whole: number): number {
  return whole <= 0 ? 100 : Math.round((part * 100) / whole);
}

/** How far matching has got, as rows: words, percent, the counts. */
export function coverageRows(c: Coverage): [string, string, string][] {
  const row = (label: string, part: number, whole: number): [string, string, string] => [label, `${percent(part, whole)}%`, `${part.toLocaleString()} of ${whole.toLocaleString()}`];
  return [
    row("Food products linked to an ingredient", c.linked, c.foodProducts),
    row("Products with a category", c.withCategory, c.products),
    row("Products with a package size", c.withPackage, c.products),
    row("Food and drink lines priced", c.foodLinesPriced, c.foodLines),
    ["Read receipts without a payment", c.receiptsWithoutTransaction.toLocaleString(), `of ${c.receipts.toLocaleString()}`],
  ];
}

/** "3 of 4 accepted", for one kind, origin and model. */
export function decidedWords(d: Decided): string {
  return `${d.accepted.toLocaleString()} of ${(d.accepted + d.rejected).toLocaleString()} accepted`;
}

/** The ingredient form's values for a new ingredient: its name, and the
 *  nutrition Open Food Facts gave, when it did. */
export function draftValues(s: Pick<Suggestion, "value">): Record<string, string | number | null> {
  const d = s.value.draft;
  return {
    name: s.value.value ?? d?.name ?? "",
    brand: d?.brand ?? null,
    barcode: d?.barcode ?? null,
    calories: d?.caloriesPer100g ?? null,
    protein: d?.proteinPer100g ?? null,
    carbs: d?.carbsPer100g ?? null,
    fat: d?.fatPer100g ?? null,
    fiber: d?.fiberPer100g ?? null,
    sugar: d?.sugarPer100g ?? null,
    sodium: d?.sodiumPer100g ?? null,
  };
}
