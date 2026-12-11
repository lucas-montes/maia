import { describe, expect, it } from "vitest";
import { customRange, dayCount, parseRange, plusDays, rangePreset, rangeWords } from "./range";

const at = (y: number, m: number, d: number, h = 0): number => new Date(y, m - 1, d, h).getTime();
const NOW = at(2026, 12, 11, 18);

describe("ranges of days", () => {
  it("counts presets back from today, today included", () => {
    const r = parseRange("30", NOW, null);
    expect(r).toEqual({ from: at(2026, 11, 12), to: at(2026, 12, 12) });
    expect(dayCount(r)).toBe(30);
    expect(dayCount(parseRange("84", NOW, null))).toBe(84);
  });

  it("starts All time on the first day there is anything", () => {
    expect(parseRange("all", NOW, at(2026, 9, 15, 13))).toEqual({ from: at(2026, 9, 15), to: at(2026, 12, 12) });
    expect(dayCount(parseRange("all", NOW, null))).toBe(1);
  });

  it("keeps two dates as whole days, the last one included", () => {
    const value = customRange(at(2026, 10, 1), at(2026, 10, 31));
    expect(value).toBe("custom:2026-10-01:2026-10-31");
    expect(rangePreset(value)).toBe("custom");
    expect(parseRange(value, NOW, null)).toEqual({ from: at(2026, 10, 1), to: at(2026, 11, 1) });
  });

  it("falls back to the last 30 days for a range it cannot read", () => {
    const fallback = parseRange("30", NOW, null);
    for (const bad of ["custom:2026-10-31:2026-10-01", "custom:2026-02-31:2026-03-02", "custom:nope", "7", ""]) {
      expect(rangePreset(bad)).toBe("30");
      expect(parseRange(bad, NOW, null)).toEqual(fallback);
    }
  });

  it("counts whole days across a change of clocks", () => {
    // Most of Europe moves its clocks on 25 October 2026; the days stay days.
    const r = parseRange("custom:2026-10-20:2026-10-30", NOW, null);
    expect(dayCount(r)).toBe(11);
    expect(new Date(plusDays(at(2026, 10, 24), 1)).getHours()).toBe(0);
    expect(new Date(r.to).getDate()).toBe(31);
  });

  it("says what the range is in words", () => {
    expect(rangeWords(parseRange("30", NOW, null), NOW)).toMatch(/ – today, 30 days$/);
    expect(rangeWords(parseRange("custom:2026-10-01:2026-10-01", NOW, null), NOW)).toMatch(/, 1 day$/);
  });
});
