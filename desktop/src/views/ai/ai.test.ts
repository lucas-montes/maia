import { describe, expect, it } from "vitest";
import { runWords, type ScheduledRun } from "../../lib/aiSetup";
import { minutesOf, modelsWords, readLimit, readSchedule, usedWords, windowWords } from "./schedule";

describe("the schedule's window", () => {
  it("reads HH:MM and nothing else", () => {
    expect(minutesOf("02:00")).toBe(120);
    expect(minutesOf("2:05")).toBe(125);
    for (const bad of ["24:00", "12:60", "12", "2am", ""]) expect(minutesOf(bad)).toBeNull();
  });
  it("says how long it is, and whether it crosses midnight", () => {
    expect(windowWords("02:00", "06:00")).toBe("02:00 to 06:00, 4 hours");
    expect(windowWords("23:30", "01:00")).toBe("23:30 to 01:00, 1 h 30 min, over midnight");
    expect(windowWords("04:00", "04:00")).toBe("All day");
    expect(windowWords("x", "04:00")).toBe("");
  });
});

describe("readSchedule", () => {
  const form = { receipt: "r1", statement: "", start: "02:00", end: "06:00", maxTries: "3" };
  it("reads the form", () => {
    expect(readSchedule(form)).toEqual({ receipt: "r1", statement: null, start: "02:00", end: "06:00", maxTries: 3 });
  });
  it("says what is wrong", () => {
    expect(readSchedule({ ...form, start: "2am" })).toBe("The window opens at a time like 02:00");
    expect(readSchedule({ ...form, maxTries: "0" })).toBe("Tries are 1 to 20");
    expect(readSchedule({ ...form, maxTries: "2.5" })).toBe("Tries are 1 to 20");
  });
});

describe("cloud limits", () => {
  it("reads calls a day, empty being no limit", () => {
    expect(readLimit(" 20 ")).toBe(20);
    expect(readLimit("0")).toBe(0);
    expect(readLimit("")).toBeNull();
    for (const bad of ["-1", "2.5", "lots"]) expect(readLimit(bad)).toEqual({ error: "Calls a day are a whole number, or empty for no limit" });
  });
  it("says what was used against each limit", () => {
    expect(usedWords(3, 20)).toBe("3 of 20");
    expect(usedWords(3, null)).toBe("3, no limit");
    const service = { service: "openrouter.ai", used: 4, limit: 20, set: false, models: [{ id: "free", used: 3, limit: 5 }, { id: "big", used: 1, limit: null }] };
    expect(modelsWords(service)).toBe("free 3 of 5, big 1");
  });
});

describe("runWords", () => {
  const run = (summary: ScheduledRun["summary"], endedAt: number | null = 2): ScheduledRun => ({ startedAt: 1, endedAt, trigger: "window", summary });
  const kind = { strategy: "Night", chosen: 4, read: 3, settled: 1, needsReview: 1, failed: 1, refused: 0, left: 1 };
  it("says what each kind did, the calls, and why it stopped", () => {
    expect(runWords(run({ receipts: kind, statements: null, cloudCalls: 7, stopped: "budget" }))).toBe(
      "3 receipts read: 1 settled, 1 to review, 1 failed; 1 left. 7 cloud calls. stopped: the day's cloud limits are reached",
    );
  });
  it("has words for a run with nothing to read, one going and one cut short", () => {
    expect(runWords(run({ receipts: { ...kind, chosen: 0 }, cloudCalls: 0 }))).toBe("Nothing to read");
    expect(runWords(run(null, null))).toBe("Reading now");
    expect(runWords(run({ interrupted: true }))).toBe("Cut short by a restart");
  });
});
