import { describe, expect, it } from "vitest";
import type { IngredientPrice, Meal, MealFood } from "./api";
import { caloriesByDay, caloriesFrom, cheapestSince, costText, dayTitle, days, latestPrice, mealCost, priceChange, priceHistory, spendByWeek, startOfWeek, usualCalories } from "./food";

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

  it("leaves days with nothing logged as gaps, and averages only logged days", () => {
    const last = caloriesByDay(meals, NOW, 4);
    expect(last.map((d) => d.calories)).toEqual([900, null, 800, 1300]);
    // Today is not over, so the usual day is 6 and 8 December.
    expect(usualCalories(meals, NOW)).toBe(850);
    expect(usualCalories([], NOW)).toBeNull();
  });

  it("adds up the cost of each week from Monday", () => {
    expect(new Date(startOfWeek(NOW)).getDay()).toBe(1);
    const weeks = spendByWeek(meals, NOW, 2);
    expect(costText(weeks[1].cost)).toBe("≥ 6.50");
    expect(weeks[0].cost.priced).toBe(false);
    // The Sunday before belongs to the week before.
    expect(weeks[0].cost.complete).toBe(false);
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
