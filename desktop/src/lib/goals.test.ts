import { describe, expect, it } from "vitest";
import { latestText, progressOf, statusOrder, targetText } from "./goals";

const numeric = { targetType: "numeric", targetValue: 100, baselineValue: 60, unit: "kg" };

describe("goal progress, as on the phone", () => {
  it("runs from the baseline to the target, held between 0 and 1", () => {
    expect(progressOf(numeric, 80)).toBe(0.5);
    expect(progressOf(numeric, 50)).toBe(0);
    expect(progressOf(numeric, 120)).toBe(1);
  });

  it("starts from zero without a baseline, and works downwards too", () => {
    expect(progressOf({ ...numeric, baselineValue: null }, 25)).toBe(0.25);
    expect(progressOf({ ...numeric, targetValue: 70, baselineValue: 80 }, 75)).toBe(0.5);
  });

  it("has none without a target, a value or a span", () => {
    expect(progressOf(numeric, null)).toBeNull();
    expect(progressOf({ ...numeric, targetType: "none" }, 80)).toBeNull();
    expect(progressOf({ ...numeric, targetValue: null }, 80)).toBeNull();
    expect(progressOf({ ...numeric, targetValue: 60 }, 80)).toBeNull();
  });

  it("is all or nothing for a yes-or-no goal", () => {
    const yes = { targetType: "boolean", targetValue: null, baselineValue: null };
    expect(progressOf(yes, 1)).toBe(1);
    expect(progressOf(yes, 0)).toBe(0);
  });
});

describe("goal words", () => {
  it("says the target and the latest value", () => {
    expect(targetText(numeric)).toBe("from 60 kg to 100 kg");
    expect(latestText(numeric, 80)).toBe("80 of 100 kg");
    expect(latestText({ ...numeric, targetType: "boolean" }, 1)).toBe("Achieved");
    expect(latestText(numeric, null)).toBe("");
  });

  it("orders active, planned, then the finished ones", () => {
    const order = ["done", "planned", "aborted", "active"].sort((a, b) => statusOrder(a) - statusOrder(b));
    expect(order).toEqual(["active", "planned", "done", "aborted"]);
  });
});
