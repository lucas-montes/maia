import { describe, expect, it } from "vitest";
import type { WorkoutRow } from "./api";
import { amountText, changeText, durationText, minutesOf, mondayOf, plannedText, setsText, trainingCalendar, weekTitle, weekTotals, weighIns, weighInAt } from "./training";

const at = (y: number, m: number, d: number, h = 18): number => new Date(y, m - 1, d, h).getTime();

function workout(id: string, date: number, extra: Partial<WorkoutRow> = {}): WorkoutRow {
  return { id, name: id, date, templateId: null, templateName: null, startedAt: null, completedAt: null, exercises: 1, sets: 3, setsDone: 3, volumeKg: 1000, meters: 0, cardioMinutes: 0, kcal: 300, ...extra };
}

// Wednesday 9 December 2026.
const now = at(2026, 12, 9, 12);

describe("weeks", () => {
  it("start on local Monday", () => {
    expect(mondayOf(at(2026, 12, 9))).toBe(new Date(2026, 11, 7).getTime());
    expect(mondayOf(at(2026, 12, 6, 23))).toBe(new Date(2026, 10, 30).getTime());
  });

  it("are named from today", () => {
    expect(weekTitle(mondayOf(now), now)).toBe("This week");
    expect(weekTitle(mondayOf(at(2026, 12, 1)), now)).toBe("Last week");
    expect(weekTitle(mondayOf(at(2026, 11, 25)), now)).toMatch(/^Week of .*23/);
  });

  it("add up their workouts, counting no calories for one that can't be estimated", () => {
    const t = weekTotals([workout("a", at(2026, 12, 7)), workout("b", at(2026, 12, 8), { kcal: null, volumeKg: 500 }), workout("c", at(2026, 12, 1))]);
    expect(t.get(mondayOf(now))).toEqual({ workouts: 2, volumeKg: 1500, kcal: 300 });
    expect(t.get(mondayOf(at(2026, 12, 1)))?.workouts).toBe(1);
  });
});

describe("a workout's row", () => {
  it("takes its time from start to finish, else from its cardio", () => {
    expect(minutesOf({ startedAt: 0, completedAt: 72 * 60_000, cardioMinutes: 0 })).toBe(72);
    expect(minutesOf({ startedAt: null, completedAt: null, cardioMinutes: 44 })).toBe(44);
    expect(minutesOf({ startedAt: null, completedAt: null, cardioMinutes: 0 })).toBeNull();
    expect(durationText(72)).toBe("1 h 12 min");
    expect(durationText(60)).toBe("1 h");
    expect(durationText(44.4)).toBe("44 min");
  });

  it("shows volume, else distance, and the sets left", () => {
    expect(amountText({ volumeKg: 7420, meters: 0 })).toBe("7,420 kg");
    expect(amountText({ volumeKg: 0, meters: 8200 })).toBe("8.2 km");
    expect(amountText({ volumeKg: 0, meters: 0 })).toBe("");
    expect(setsText({ sets: 19, setsDone: 18 })).toBe("18 of 19");
    expect(setsText({ sets: 19, setsDone: 19 })).toBe("19");
  });

  it("says a set in words", () => {
    expect(plannedText({ reps: 6, weightKg: 82.5, durationMinutes: null, distanceMeters: null })).toBe("82.5 kg × 6");
    expect(plannedText({ reps: 12, weightKg: null, durationMinutes: null, distanceMeters: null })).toBe("12 reps");
    expect(plannedText({ reps: null, weightKg: null, durationMinutes: 30, distanceMeters: 5000 })).toBe("30 min · 5 km");
    expect(plannedText({ reps: null, weightKg: null, durationMinutes: null, distanceMeters: null })).toBe("");
  });
});

describe("the training calendar", () => {
  const rows = [
    workout("heavy", at(2026, 12, 7), { volumeKg: 10000 }),
    workout("light", at(2026, 12, 3), { volumeKg: 2000 }),
    workout("run", at(2026, 11, 29), { volumeKg: 0, meters: 8000, cardioMinutes: 44 }),
    workout("old", at(2026, 1, 5)),
  ];
  const cal = trainingCalendar(rows, now, 4);

  it("has whole weeks, Monday first, ending with this one", () => {
    expect(cal.weeks).toHaveLength(4);
    expect(cal.weeks[3].monday).toBe(mondayOf(now));
    expect(cal.weeks.every((w) => w.days.length === 7 && new Date(w.days[0].date).getDay() === 1)).toBe(true);
  });

  it("shades a day by what was lifted, and marks cardio and the days to come", () => {
    const day = (y: number, m: number, d: number) => cal.weeks.flatMap((w) => w.days).find((x) => x.date === new Date(y, m - 1, d).getTime())!;
    expect(day(2026, 12, 7).level).toBe(3);
    expect(day(2026, 12, 3).level).toBe(1);
    expect(day(2026, 11, 29).level).toBe("cardio");
    expect(day(2026, 12, 8).level).toBe("none");
    expect(day(2026, 12, 10).future).toBe(true);
    expect(day(2026, 12, 9).future).toBe(false);
  });

  it("counts only its own weeks, and finds the empty ones", () => {
    expect(cal.workouts).toBe(3);
    expect(cal.emptyWeeks).toEqual([cal.weeks[0].monday]);
    expect(cal.usual?.volumeKg).toBe(1000);
  });
});

describe("weight", () => {
  const day = (d: number, kg: number | null) => ({ id: `d${d}`, date: at(2026, 12, d, 7), weightKg: kg, heightCm: null });
  const list = weighIns([day(9, 79), day(1, 81), day(2, null), day(8, 80), day(3, 82)]);

  it("leaves out entries without a weight and goes oldest first", () => {
    expect(list.map((w) => w.id)).toEqual(["d1", "d3", "d8", "d9"]);
  });

  it("averages the seven days ending on each weigh-in", () => {
    expect(list[1].average).toBe(81.5);
    // 3 Dec is in the seven days ending 9 Dec; 1 Dec is not.
    expect(list[2].average).toBe(81);
    expect(list[3].average).toBe(80.33333333333333);
    expect(list[3].change).toBe(-1);
    expect(list[0].change).toBeNull();
  });

  it("finds the weigh-in on or before a day, and says a change", () => {
    expect(weighInAt(list, at(2026, 12, 5))?.id).toBe("d3");
    expect(weighInAt(list, at(2026, 11, 1))).toBeNull();
    expect(changeText(-1.24)).toBe("−1.2 kg");
    expect(changeText(0.4)).toBe("+0.4 kg");
    expect(changeText(0.02)).toBe("±0 kg");
  });
});
