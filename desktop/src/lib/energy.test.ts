import { describe, expect, it } from "vitest";
import type { Timeline, TimelineDay } from "./api";
import { basisWords, macroShares, mondayOf, points, restingPoint } from "./energy";

function day(d: string, over: Partial<TimelineDay> = {}): TimelineDay {
  return { day: d, eaten: null, intakeTrend: null, weightKg: null, weightTrend: null, bmr: 1700, tdee: 2000, observedTdee: null, workouts: [], spent: 0, ...over };
}

const basis: Timeline["basis"] = { fromPhone: true, age: 36, sex: "male", heightCm: 181, activityLevel: "veryActive", activityFactor: 1.9, formula: "mifflinStJeor", assumed: [] };

function timeline(days: TimelineDay[]): Timeline {
  return { from: days[0].day, to: days[days.length - 1].day, today: days[days.length - 1].day, basis, days };
}

/** `count` days from 1 September 2026, a Tuesday. */
function run(count: number, each: (i: number) => Partial<TimelineDay> = () => ({})): TimelineDay[] {
  return Array.from({ length: count }, (_, i) => {
    const d = new Date(2026, 8, 1 + i);
    const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    return day(iso, each(i));
  });
}

describe("the Overview's days", () => {
  it("keeps days up to 92 of them", () => {
    const p = points(timeline(run(92)));
    expect(p.by).toBe("day");
    expect(p.points).toHaveLength(92);
  });

  it("folds longer ranges into weeks from Monday, averaging only logged days", () => {
    const days = run(100, (i) => ({
      eaten: i % 2 ? null : { calories: 2000 + i, protein: 100, carbs: 200, fat: 70 },
      weightKg: i === 3 ? 80 : null,
      weightTrend: 80 - i / 100,
      observedTdee: i < 5 ? 2400 : null,
      spent: 10,
      workouts: i === 2 ? [{ name: "Run", kcal: 500, partial: false, volumeKg: 0 }] : [],
    }));
    const p = points(timeline(days));
    expect(p.by).toBe("week");
    // 1 Sep is a Tuesday: the first week has 6 days, 1 to 6 September.
    const first = p.points[0];
    expect([first.first, first.last, first.days, first.logged]).toEqual(["2026-09-01", "2026-09-06", 6, 3]);
    expect(first.eaten?.calories).toBe((2000 + 2002 + 2004) / 3);
    expect(first.weightKg).toBe(80);
    expect(first.weightTrend).toBeCloseTo(80 - 5 / 100);
    expect(first.observedTdee).toBe(2400);
    expect(first.spent).toBe(60);
    expect(first.workouts).toHaveLength(1);
    expect(mondayOf(p.points[1].first)).toBe(p.points[1].first);
  });

  it("splits a day's calories into shares, and has none for a gap", () => {
    const s = macroShares({ calories: 0, protein: 100, carbs: 200, fat: 400 / 9 })!;
    expect([s.protein, s.carbs, s.fat].map(Math.round)).toEqual([25, 50, 25]);
    expect(macroShares(null)).toBeNull();
  });

  it("reads out the last whole day until something is pointed at", () => {
    const p = points(timeline(run(3))).points;
    expect(restingPoint(p, p[2].last)).toBe(1);
    expect(restingPoint(p, "2027-01-01")).toBe(2);
    expect(restingPoint(p.slice(0, 1), p[0].last)).toBe(0);
    expect(restingPoint([], "2026-09-01")).toBe(-1);
  });

  it("says where TDEE comes from, and what the phone has not set", () => {
    expect(basisWords(basis)).toMatch(/From the phone: 36 years, male, 181 cm, very active activity \(× 1.9\)/);
    expect(basisWords({ ...basis, fromPhone: false, assumed: ["age", "sex"] })).toMatch(/has not sent its profile.*used for: age, sex\.$/);
  });
});
