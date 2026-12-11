import { describe, expect, it } from "vitest";
import type { IngredientPrice, Meal, MealFood } from "./api";
import { buckets, calorieTrend, caloriesFrom, cheapestSince, costText, dayTitle, days, latestPrice, mealCost, priceChange, priceHistory, rangeSummary, startOfWeek } from "./food";

const at = (y: number, m: number, d: number, h = 12): number => new Date(y, m - 1, d, h).getTime();
const NOW = at(2026, 12, 9, 18); // a Wednesday

function food(calories: number, cost: number | null, complete = true): MealFood {
  return { id: `f${calories}`, foodId: "x", kind: "recipe", itemId: "x", name: "X", amount: 100, calories, protein: 10, carbs: 20, fat: 5, cost, costComplete: complete };
}

function meal(id: string, eatenAt: number, foods: MealFood[]): Meal {
  const priced = foods.filter((f) => f.cost !== null);
  return {
    id,
    name: "",
    eatenAt,
    foods,
    cost: priced.length ? priced.reduce((s, f) => s + (f.cost ?? 0), 0) : null,
    costComplete: foods.every((f) => f.cost !== null && f.costComplete),
  };
}

describe("days of meals", () => {
  const meals = [
    meal("a", at(2026, 12, 9, 8), [food(500, 1)]),
    meal("b", at(2026, 12, 9, 13), [food(700, 2.5), food(100, null)]),
    meal("c", at(2026, 12, 8, 23, ), [food(800, 3)]),
    meal("d", at(2026, 12, 6), [food(900, null)]),
  ];

  it("names today and yesterday", () => {
    expect(dayTitle(at(2026, 12, 9), NOW)).toMatch(/^Today, /);
    expect(dayTitle(at(2026, 12, 8), NOW)).toMatch(/^Yesterday, /);
    expect(dayTitle(at(2026, 12, 7), NOW)).not.toMatch(/Today|Yesterday|2026/);
    expect(dayTitle(at(2025, 12, 7), NOW)).toMatch(/2025/);
  });

  it("adds up each day, and says when part of its cost is unknown", () => {
    const all = days(meals);
    const today = all.get(new Date(2026, 11, 9).getTime())!;
    expect(today).toMatchObject({ calories: 1300, protein: 30, meals: 2 });
    expect(costText(today.cost)).toBe("≥ 3.50");
    expect(costText(all.get(new Date(2026, 11, 8).getTime())!.cost)).toBe("3.00");
    expect(costText(all.get(new Date(2026, 11, 6).getTime())!.cost)).toBe("–");
  });

  it("adds up the cost of each week from Monday", () => {
    expect(new Date(startOfWeek(NOW)).getDay()).toBe(1);
    const weeks = buckets(meals, at(2026, 11, 30, 0), at(2026, 12, 10, 0), NOW, "week");
    expect(costText(weeks[1].cost)).toBe("≥ 6.50");
    // The Sunday before belongs to the week before, and has no price.
    expect(weeks[0].cost.priced).toBe(false);
  });

  it("an empty meal costs nothing", () => {
    expect(mealCost({ foods: [], cost: null, costComplete: false })).toEqual({ total: 0, priced: false, complete: true });
  });

  it("counts calories from the macros", () => {
    expect(caloriesFrom({ protein: 10, carbs: 20, fat: 5 })).toEqual({ protein: 40, carbs: 80, fat: 45 });
  });
});

describe("ingredient prices", () => {
  const price = (id: string, storeId: string, p: number, grams: number | null, date: number, currencyCode = "EUR"): IngredientPrice => ({
    id,
    storeId,
    price: p,
    currencyCode,
    packageGrams: grams,
    recordedAt: date,
    sourceUrl: null,
  });
  const prices = [
    price("1", "corner", 4.75, 500, at(2026, 12, 2)),
    price("2", "value", 8.9, 1000, at(2026, 10, 21)),
    price("3", "corner", 4.25, 500, at(2026, 1, 10)),
    price("4", "fresh", 3.0, null, at(2026, 12, 5)),
    price("5", "abroad", 1.0, 1000, at(2026, 11, 1), "USD"),
  ];

  it("takes the latest price that has a package weight", () => {
    expect(latestPrice(prices)).toMatchObject({ id: "1", per100g: 0.95 });
    expect(latestPrice([prices[3]])).toBeNull();
  });

  it("finds the cheapest in a time, in one currency", () => {
    expect(cheapestSince(prices, at(2026, 9, 9))).toMatchObject({ storeId: "value" });
    expect(cheapestSince(prices, at(2026, 11, 9))).toMatchObject({ storeId: "corner" });
  });

  it("follows the price over time", () => {
    expect(priceHistory(prices, 0).map((p) => p.value.toFixed(2))).toEqual(["0.85", "0.89", "0.95"]);
    expect(priceChange(prices, 0)).toBeCloseTo(0.95 / 0.85 - 1);
    expect(priceChange(prices, at(2026, 11, 1))).toBeNull();
  });
});

describe("a range of days", () => {
  const day = (d: number): number => new Date(2026, 11, d).getTime();
  // 1 to 9 December 2026 (Tue to Wed); nothing logged on the 3rd and 4th.
  const logged = [1, 2, 5, 6, 7, 8, 9];
  const meals = logged.map((d) => meal(`m${d}`, at(2026, 12, d, 13), [food(1000 + d * 100, d === 5 ? null : 2)]));

  it("averages only the logged days, and says how many there were", () => {
    const s = rangeSummary(meals, day(1), day(10));
    expect(s).toMatchObject({ days: 9, logged: 7, meals: 7 });
    expect(s.average?.calories).toBeCloseTo((1100 + 1200 + 1500 + 1600 + 1700 + 1800 + 1900) / 7);
    expect(costText(s.cost)).toBe("≥ 12.00");
  });

  it("has no average when nothing was logged", () => {
    const s = rangeSummary(meals, day(3), day(5));
    expect(s).toMatchObject({ days: 2, logged: 0, average: null });
    expect(costText(s.cost)).toBe("–");
  });

  it("follows a 7-day trend, without today until it is over", () => {
    const all = days(meals);
    // Today (the 9th) is not over, so the 7 days end on the 8th: 2 to 8 December.
    expect(calorieTrend(all, day(9), NOW)).toBe((1200 + 1500 + 1600 + 1700 + 1800) / 5);
    expect(calorieTrend(all, day(7), NOW)).toBe((1100 + 1200 + 1500 + 1600 + 1700) / 5);
    // 27 November to 3 December: only two logged days, too few.
    expect(calorieTrend(all, day(3), NOW)).toBeNull();
  });

  it("splits a range by day, leaving gaps", () => {
    const b = buckets(meals, day(2), day(6), NOW, "day");
    expect(b.map((x) => x.average?.calories ?? null)).toEqual([1200, null, null, 1500]);
    expect(b.every((x) => x.days === 1)).toBe(true);
  });

  it("splits a range by week from Monday, cutting the edge weeks to the range", () => {
    const b = buckets(meals, day(1), day(10), NOW, "week");
    expect(b.map((x) => [new Date(x.start).getDate(), x.days, x.logged])).toEqual([
      [1, 6, 4],
      [7, 3, 3],
    ]);
    expect(new Date(b[1].start).getDay()).toBe(1);
  });
});
