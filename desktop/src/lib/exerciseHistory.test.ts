import { describe, expect, it } from "vitest";
import type { DoneSet, TrainedWorkout } from "./api";
import { bestEver, bestSet, changeText, measureOf, progress, questions, setText, sixMonthsBefore, textList } from "./exerciseHistory";

const lift = (weightKg: number | null, reps: number | null): DoneSet => ({ weightKg, reps, minutes: null, meters: null });
const run = (meters: number | null, minutes: number | null): DoneSet => ({ weightKg: null, reps: null, minutes, meters });
const workout = (date: number, ...sets: DoneSet[]): TrainedWorkout => ({ id: String(date), name: "W", date, sets });

describe("what counts in an exercise", () => {
  it("is the weight, the distance, the time or the repetitions", () => {
    expect(measureOf([workout(1, lift(null, 12)), workout(0, lift(10, 8))])).toBe("weight");
    expect(measureOf([workout(1, run(5000, 30))])).toBe("distance");
    expect(measureOf([workout(1, run(null, 30))])).toBe("time");
    expect(measureOf([workout(1, lift(0, 12))])).toBe("reps");
  });

  it("takes the heaviest set, then the one with more repetitions", () => {
    expect(bestSet([lift(80, 6), lift(85, 4), lift(85, 5), lift(60, 20)], "weight")).toEqual(lift(85, 5));
  });

  it("does not count a weight that was not lifted", () => {
    expect(bestSet([lift(80, 6), lift(100, 0)], "weight")).toEqual(lift(80, 6));
    expect(bestSet([lift(null, 6)], "weight")).toBeNull();
  });

  it("dates a best set from the first time", () => {
    expect(bestEver([workout(3, lift(85, 5)), workout(2, lift(85, 5)), workout(1, lift(85, 3))], "weight")?.date).toBe(2);
  });
});

describe("progress", () => {
  const history = [workout(40, lift(200, 1)), workout(30, lift(82.5, 5), lift(80, 8)), workout(20, lift(null, 5)), workout(10, lift(80, 5)), workout(5, lift(120, 1))];
  it("has one value per workout, oldest first, inside the period", () => {
    const points = progress(history, "weight", 10, 30);
    expect(points.map((p) => [p.date, p.value])).toEqual([[10, 80], [30, 82.5]]);
    expect(changeText(points, "weight")).toBe(`+${(2.5).toLocaleString()} kg`);
    expect(changeText([...points].reverse(), "weight")).toBe(`−${(2.5).toLocaleString()} kg`);
    expect(changeText([points[0]], "weight")).toBe("No change");
  });
  it("starts six months back, on a day that exists", () => {
    expect(new Date(sixMonthsBefore(new Date(2026, 11, 9, 15))).toDateString()).toBe(new Date(2026, 5, 9).toDateString());
    expect(new Date(sixMonthsBefore(new Date(2026, 7, 31))).toDateString()).toBe(new Date(2026, 1, 28).toDateString());
  });
});

describe("words", () => {
  it("describes each kind of set", () => {
    expect(setText(lift(85, 5))).toBe("85 kg × 5");
    expect(setText(lift(0, 1))).toBe("1 rep");
    expect(setText(run(8000, 45))).toBe("8 km in 45 min");
    expect(setText(run(400, null))).toBe("400 m");
    expect(setText(run(null, 20))).toBe("20 min");
  });
  it("reads the catalogue's lists", () => {
    expect(textList('["One","",2,"Two"]')).toEqual(["One", "Two"]);
    expect(textList("Just text")).toEqual(["Just text"]);
    expect(textList(null)).toEqual([]);
  });
  it("puts the catalogue's broken questions together", () => {
    const text = "Row\nFAQs\nCan beginners do the\nRow\n?\nYes.\nWhat else?\nThis: one.\nThat: two.";
    expect(questions(text, "Row")).toEqual([
      { question: "Can beginners do the Row?", answer: ["Yes."] },
      { question: "What else?", answer: ["This: one.", "That: two."] },
    ]);
    expect(questions(null, "Row")).toEqual([]);
  });
});
