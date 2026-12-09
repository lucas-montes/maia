import { describe, expect, it } from "vitest";
import { clockValue, dayValue, parseClock, parseDay, readEvent, type EventFields } from "./eventForm";

const form = (over: Partial<EventFields> = {}): EventFields => ({
  title: "Dentist",
  day: "2026-12-09",
  start: "",
  end: "",
  notes: "",
  ...over,
});

describe("readEvent", () => {
  it("reads a timed event", () => {
    expect(readEvent(form({ title: " Dentist ", start: "9:30", end: "10:15", notes: " Bring card " }))).toEqual({
      event: {
        title: "Dentist",
        date: new Date(2026, 11, 9).getTime(),
        startTimeMinutes: 570,
        endTimeMinutes: 615,
        notes: "Bring card",
      },
    });
  });

  it("needs no time, and no end", () => {
    expect(readEvent(form())).toMatchObject({ event: { startTimeMinutes: null, endTimeMinutes: null, notes: null } });
    expect(readEvent(form({ start: "00:00" }))).toMatchObject({ event: { startTimeMinutes: 0, endTimeMinutes: null } });
  });

  it("says which field is wrong", () => {
    expect(readEvent(form({ title: "  ", day: "" }))).toEqual({ errors: { title: expect.any(String), day: expect.any(String) } });
    expect(readEvent(form({ end: "10:00" }))).toEqual({ errors: { start: expect.any(String) } });
    expect(readEvent(form({ start: "23:00", end: "01:00" }))).toEqual({ errors: { end: expect.any(String) } });
    expect(readEvent(form({ start: "25:00" }))).toEqual({ errors: { start: expect.any(String) } });
  });
});

it("refuses days and times that do not exist", () => {
  expect(parseDay("2026-02-31")).toBeNull();
  expect(parseClock("12:60")).toBeNull();
  expect(dayValue(parseDay("2028-02-29")!)).toBe("2028-02-29");
});

it("shows a time the way it is read", () => {
  expect(clockValue(parseClock("9:05"))).toBe("09:05");
  expect(clockValue(0)).toBe("00:00");
  expect(clockValue(null)).toBe("");
});
