import { describe, expect, it } from "vitest";
import { hoursShown, place } from "./timeline";

const task = (name: string, start: number | null, end: number | null) => ({ name, startTimeMinutes: start, endTimeMinutes: end });
const lanes = (tasks: ReturnType<typeof task>[]): string[] => place(tasks).map((p) => `${p.task.name} ${p.lane + 1}/${p.lanes}`);

describe("place", () => {
  it("gives tasks that do not overlap the whole width", () => {
    expect(lanes([task("b", 600, 660), task("a", 540, 600), task("any", null, null)])).toEqual(["a 1/1", "b 1/1"]);
  });
  it("puts overlapping ones side by side, and reuses a free column", () => {
    expect(lanes([task("a", 540, 720), task("b", 560, 600), task("c", 600, 660), task("d", 800, 830)])).toEqual(["a 1/2", "b 2/2", "c 2/2", "d 1/1"]);
  });
  it("makes up an end, and keeps the day's edges", () => {
    const span = (s: number, e: number | null): number[] => place([task("x", s, e)]).flatMap((p) => [p.start, p.end]);
    expect(span(540, null)).toEqual([540, 570]);
    expect(span(540, 545)).toEqual([540, 570]);
    expect(span(1380, 60)).toEqual([1380, 1440]);
    expect(span(1435, null)).toEqual([1410, 1440]);
  });
  it("is empty for an empty day", () => expect(place([])).toEqual([]));
});

describe("hoursShown", () => {
  it("is 8 to 21 on an ordinary day", () => expect(hoursShown([{ start: 540, end: 600 }], 860)).toEqual({ from: 8, to: 21 }));
  it("grows for early and late tasks and for the clock", () => {
    expect(hoursShown([{ start: 390, end: 1410 }], 860)).toEqual({ from: 6, to: 24 });
    expect(hoursShown([], 23 * 60 + 59)).toEqual({ from: 8, to: 24 });
    expect(hoursShown([], 30)).toEqual({ from: 0, to: 21 });
  });
});
