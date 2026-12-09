import { describe, expect, it } from "vitest";
import { inOrder, notEstimated, spendingComparison, taskTime, usualWeek } from "./overviewText";
import type { CalendarOccurrence } from "./recurrence";

describe("spendingComparison", () => {
  const upTo = (days: number, total: number): number[] => Array.from({ length: days }, (_, i) => (total * (i + 1)) / days);
  const say = (month: string, current: number[], previous: number[]): string => spendingComparison({ month, current, previous, categories: [] }, "en");

  it("compares a month in progress with the same day", () => {
    const november = Array.from({ length: 30 }, (_, i) => (i < 9 ? 1064 : 1486));
    expect(say("2026-12-01", upTo(9, 1010), november)).toBe("54 less than by the same day in November");
  });
  it("compares a whole month with a whole month, whatever their lengths", () => {
    expect(say("2026-10-01", upTo(31, 1500), upTo(30, 1200))).toBe("300 more than in September");
  });
  it("says when nothing changed, and crosses the year", () => {
    expect(say("2026-01-01", upTo(31, 100), upTo(31, 100.2))).toBe("The same as in December");
  });
});

it("names the workouts an estimate leaves out", () => {
  const week = { week: "2026-12-07", workouts: 2, volumeKg: 0, kcal: 0, notEstimated: 1 };
  expect(notEstimated([{ ...week, notEstimated: 0 }])).toBe("");
  expect(notEstimated([week])).toMatch(/^1 workout is /);
  expect(notEstimated([week, week])).toMatch(/^2 workouts are /);
});

it("takes the usual week from past weeks with training", () => {
  const week = (workouts: number, volumeKg: number) => ({ week: "", workouts, volumeKg, kcal: 0, notEstimated: 0 });
  expect(usualWeek([week(2, 100), week(0, 0), week(3, 200), week(1, 999)], (w) => w.volumeKg)).toBe(150);
  expect(usualWeek([week(0, 0), week(1, 50)], (w) => w.volumeKg)).toBeNull();
});

describe("tasks", () => {
  const task = (title: string, start: number | null, end: number | null = null, done = false): CalendarOccurrence =>
    ({ title, done, startTimeMinutes: start, endTimeMinutes: end }) as CalendarOccurrence;
  it("say their time", () => {
    expect([taskTime(task("", 545, 600)), taskTime(task("", 0)), taskTime(task("", null))]).toEqual(["09:05–10:00", "00:00", "Any time"]);
  });
  it("go by time, then any time, then done", () => {
    const sorted = inOrder([task("Done", 60, null, true), task("Shoes", null), task("Skate", 1110), task("Call", 900)]);
    expect(sorted.map((t) => t.title)).toEqual(["Call", "Skate", "Shoes", "Done"]);
  });
});
