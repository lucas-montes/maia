import { api, isEnvelopeFailure, unwrapList, type Ingredient, type Meal, type Recipe, type StoreDetails } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { caloriesFrom, costText, type Cost, type Macros } from "../lib/food";

/* What the Food pages load and draw alike. */

export type StoreRow = StoreDetails & { createdAt: number; receiptCount: number; priceCount: number };

/** The data of an envelope, or an error with the server's words. */
export function must<T>(res: unknown, what: string): T {
  const failure = isEnvelopeFailure(res);
  if (failure) throw new Error(failure);
  const data = (res as { data?: T } | null)?.data;
  if (data === undefined) throw new Error(`no ${what} in the answer`);
  return data;
}

export async function loadMeals(): Promise<Meal[]> {
  return must<Meal[]>(await api.listMealCosts(), "meals");
}

export async function loadRecipes(): Promise<Recipe[]> {
  return must<Recipe[]>(await api.listRecipes(), "recipes");
}

export async function loadIngredients(): Promise<Ingredient[]> {
  const res = await api.listIngredients();
  const failure = isEnvelopeFailure(res);
  if (failure) throw new Error(failure);
  return unwrapList(res) as Ingredient[];
}

export async function loadStores(): Promise<StoreRow[]> {
  const res = await api.listStores();
  const failure = isEnvelopeFailure(res);
  if (failure) throw new Error(failure);
  return unwrapList(res) as StoreRow[];
}

let base: Promise<string> | null = null;

/** The currency costs are worked out in. */
export function baseCurrency(): Promise<string> {
  base ??= api
    .getBaseCurrency()
    .then((res) => (res.success && res.data ? res.data : "EUR"))
    .catch(() => "EUR");
  return base;
}

export const whole = (n: number): string => Math.round(n).toLocaleString();
export const grams = (n: number): string => `${n < 10 && n % 1 ? n.toFixed(1) : Math.round(n).toLocaleString()} g`;
export const oneDecimal = (n: number | null | undefined): string => (n === null || n === undefined ? "–" : n.toFixed(1));

/** "20:10" */
export const timeOf = (ms: number): string => new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

/** "7 Dec", or "7 Dec 2025" in another year. */
export function shortDate(ms: number): string {
  const d = new Date(ms);
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", ...(d.getFullYear() === new Date().getFullYear() ? {} : { year: "numeric" }) });
}

/** Parts of a whole as one bar with a key: name, color and what to show. */
export function shares(label: string, parts: { name: string; value: number; color: string; words: string }[]): string {
  const total = parts.reduce((s, p) => s + Math.max(p.value, 0), 0);
  if (total <= 0) return "";
  return `<div class="food-split"><small>${escapeHtml(label)}</small>
    <div class="ui-split" aria-hidden="true">${parts.map((p) => `<i style="flex: ${Math.max(p.value, 0)} 1 0.25rem; background: ${p.color}"></i>`).join("")}</div>
    <div class="ui-key">${parts.map((p) => `<span><i style="background: ${p.color}"></i>${escapeHtml(p.name)}<strong>${escapeHtml(p.words)}</strong></span>`).join("")}</div></div>`;
}

/** The colors of protein, carbs and fat, the same on every page. */
export const MACRO_COLORS = { protein: "var(--p-data-2)", carbs: "var(--p-data-3)", fat: "var(--p-data-1)" };

/** Where the calories come from: protein, carbs and fat, with their shares. */
export function macroSplit(m: Pick<Macros, "protein" | "carbs" | "fat">): string {
  const from = caloriesFrom(m);
  const total = from.protein + from.carbs + from.fat;
  if (total <= 0) return "";
  const share = (n: number): string => `${Math.round((n / total) * 100)}%`;
  return shares("Where the calories came from", [
    { name: "Protein", value: from.protein, color: MACRO_COLORS.protein, words: share(from.protein) },
    { name: "Carbs", value: from.carbs, color: MACRO_COLORS.carbs, words: share(from.carbs) },
    { name: "Fat", value: from.fat, color: MACRO_COLORS.fat, words: share(from.fat) },
  ]);
}

/** Figures in a row: a small label over a large number and its unit. */
export function figures(list: [label: string, value: string, unit?: string][]): string {
  return `<div class="food-figures">${list
    .map(([label, value, unit], i) => `<div><small>${escapeHtml(label)}</small><b class="${i === 0 ? "food-big" : ""}">${escapeHtml(value)}${unit ? ` <span>${escapeHtml(unit)}</span>` : ""}</b></div>`)
    .join("")}</div>`;
}

/** The meal's name, or "Meal" for the many that have none. */
export const mealName = (m: Pick<Meal, "name">): string => m.name?.trim() || "Meal";

/** A cost, saying on hover why it is "at least" or missing. */
export function costCell(cost: Cost): string {
  const why = !cost.priced ? "Nothing in it has a price yet" : cost.complete ? "" : "At least this: some of it has no price yet";
  return `<span${why ? ` class="ui-note" title="${why}"` : ""}>${escapeHtml(costText(cost))}</span>`;
}
