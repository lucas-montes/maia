import { describe, expect, it } from "vitest";
import { inOrder, taskTime } from "./overviewText";
import type { CalendarOccurrence } from "./recurrence";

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
