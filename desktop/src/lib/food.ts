import type { IngredientPrice, Meal } from "./api";

/* The arithmetic behind the Food pages: days and weeks of meals, what they
   cost, and what an ingredient costs per 100 g. Days start at local midnight,
   like on the phone. */

const DAY = 24 * 3600 * 1000;

export interface Macros {
  calories: number;
  protein: number;
  carbs: number;
  fat: number;
}

/** What something cost: the sum of the priced parts, whether any part had a
 *  price, and whether every part did. */
export interface Cost {
  total: number;
  priced: boolean;
  complete: boolean;
}

export function startOfDay(ms: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** Monday, at midnight. */
export function startOfWeek(ms: number): number {
  const d = new Date(startOfDay(ms));
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
  return d.getTime();
}

function addDays(ms: number, days: number): number {
  const d = new Date(ms);
  d.setDate(d.getDate() + days);
  return d.getTime();
}

/** "Today, Wed 9 Dec", "Yesterday, Tue 8 Dec", "Mon 7 Dec", "Sat 6 Dec 2025". */
export function dayTitle(ms: number, now: number): string {
  const day = startOfDay(ms);
  const today = startOfDay(now);
  const d = new Date(ms);
  const words = d.toLocaleDateString(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
    ...(d.getFullYear() === new Date(now).getFullYear() ? {} : { year: "numeric" }),
  });
  if (day === today) return `Today, ${words}`;
  if (day === addDays(today, -1)) return `Yesterday, ${words}`;
  return words;
}

export function mealMacros(meal: Pick<Meal, "foods">): Macros {
  return meal.foods.reduce(
    (sum, f) => ({ calories: sum.calories + f.calories, protein: sum.protein + f.protein, carbs: sum.carbs + f.carbs, fat: sum.fat + f.fat }),
    { calories: 0, protein: 0, carbs: 0, fat: 0 },
  );
}

/** A meal's cost as a `Cost`; a meal with no foods costs nothing and is complete. */
export function mealCost(meal: Pick<Meal, "cost" | "costComplete" | "foods">): Cost {
  if (!meal.foods.length) return { total: 0, priced: false, complete: true };
  return { total: meal.cost ?? 0, priced: meal.cost !== null, complete: meal.cost !== null && meal.costComplete };
}

export function addCost(a: Cost, b: Cost): Cost {
  return { total: a.total + b.total, priced: a.priced || b.priced, complete: a.complete && b.complete };
}

export const NO_COST: Cost = { total: 0, priced: false, complete: true };

/** "2.40", "≥ 2.40" when part of it has no price, "–" when none of it has. */
export function costText(cost: Cost): string {
  if (!cost.priced) return "–";
  return `${cost.complete ? "" : "≥ "}${cost.total.toFixed(2)}`;
}

export interface Day extends Macros {
  /** Local midnight. */
  start: number;
  cost: Cost;
  meals: number;
}

/** Each day that has meals, by its start. */
export function days(meals: Meal[]): Map<number, Day> {
  const out = new Map<number, Day>();
  for (const meal of meals) {
    const start = startOfDay(meal.eatenAt);
    const day = out.get(start) ?? { start, calories: 0, protein: 0, carbs: 0, fat: 0, cost: NO_COST, meals: 0 };
    const m = mealMacros(meal);
    out.set(start, {
      start,
      calories: day.calories + m.calories,
      protein: day.protein + m.protein,
      carbs: day.carbs + m.carbs,
      fat: day.fat + m.fat,
      cost: addCost(day.cost, mealCost(meal)),
      meals: day.meals + 1,
    });
  }
  return out;
}

/** Calories of each of the last `count` days, today last; null for a day with
 *  nothing logged. */
export function caloriesByDay(meals: Meal[], now: number, count: number): { start: number; calories: number | null }[] {
  const all = days(meals);
  const today = startOfDay(now);
  return Array.from({ length: count }, (_, i) => {
    const start = addDays(today, i - count + 1);
    return { start, calories: all.get(start)?.calories ?? null };
  });
}

/** The average of the logged days among the `count` days before today, or
 *  null when none was logged. Today is left out: it is not over. */
export function usualCalories(meals: Meal[], now: number, count = 28): number | null {
  const all = days(meals);
  const today = startOfDay(now);
  const logged: number[] = [];
  for (let i = 1; i <= count; i++) {
    const day = all.get(addDays(today, -i));
    if (day) logged.push(day.calories);
  }
  return logged.length ? logged.reduce((a, b) => a + b, 0) / logged.length : null;
}

/** What the meals of each of the last `count` weeks cost, this week last. */
export function spendByWeek(meals: Meal[], now: number, count: number): { start: number; cost: Cost }[] {
  const thisWeek = startOfWeek(now);
  const weeks = Array.from({ length: count }, (_, i) => ({ start: addDays(thisWeek, (i - count + 1) * 7), cost: NO_COST }));
  const first = weeks[0].start;
  for (const meal of meals) {
    if (meal.eatenAt < first || meal.eatenAt > now) continue;
    const week = weeks.find((w) => w.start === startOfWeek(meal.eatenAt));
    if (week) week.cost = addCost(week.cost, mealCost(meal));
  }
  return weeks;
}

/** The calories from protein, carbs and fat (4, 4 and 9 kcal a gram). */
export function caloriesFrom(m: Pick<Macros, "protein" | "carbs" | "fat">): { protein: number; carbs: number; fat: number } {
  return { protein: m.protein * 4, carbs: m.carbs * 4, fat: m.fat * 9 };
}

// ---- Ingredient prices ----

/** The price of 100 g, or null without the package's weight. */
export function per100g(p: Pick<IngredientPrice, "price" | "packageGrams">): number | null {
  return p.packageGrams && p.packageGrams > 0 ? (p.price / p.packageGrams) * 100 : null;
}

/** The latest price that can be compared per 100 g. */
export function latestPrice(prices: IngredientPrice[]): (IngredientPrice & { per100g: number }) | null {
  const priced = prices
    .map((p) => ({ ...p, per100g: per100g(p) }))
    .filter((p): p is IngredientPrice & { per100g: number } => p.per100g !== null)
    .sort((a, b) => b.recordedAt - a.recordedAt);
  return priced[0] ?? null;
}

/** The cheapest price per 100 g since `since`, among prices in the latest one's
 *  currency, so two currencies are never compared. */
export function cheapestSince(prices: IngredientPrice[], since: number): (IngredientPrice & { per100g: number }) | null {
  const latest = latestPrice(prices);
  if (!latest) return null;
  const options = prices
    .filter((p) => p.recordedAt >= since && p.currencyCode === latest.currencyCode)
    .map((p) => ({ ...p, per100g: per100g(p) }))
    .filter((p): p is IngredientPrice & { per100g: number } => p.per100g !== null)
    .sort((a, b) => a.per100g - b.per100g || b.recordedAt - a.recordedAt);
  return options[0] ?? null;
}

/** Prices per 100 g in the latest one's currency from `since`, oldest first. */
export function priceHistory(prices: IngredientPrice[], since: number): { date: number; value: number; storeId: string }[] {
  const latest = latestPrice(prices);
  if (!latest) return [];
  return prices
    .filter((p) => p.recordedAt >= since && p.currencyCode === latest.currencyCode)
    .map((p) => ({ date: p.recordedAt, value: per100g(p), storeId: p.storeId }))
    .filter((p): p is { date: number; value: number; storeId: string } => p.value !== null)
    .sort((a, b) => a.date - b.date);
}

/** How much the price per 100 g changed from the first to the latest since
 *  `since`, as a share: 0.12 is 12% more. Null with fewer than two prices. */
export function priceChange(prices: IngredientPrice[], since: number): number | null {
  const history = priceHistory(prices, since);
  if (history.length < 2 || history[0].value <= 0) return null;
  return history[history.length - 1].value / history[0].value - 1;
}

export const DAY_MS = DAY;
