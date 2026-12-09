import { describe, expect, it } from "vitest";
import { parseNumber, readValues, type Field } from "./form";
import { listState, matches, neighbours } from "./listState";
import { facts } from "./parts";

describe("parseNumber", () => {
  it.each([["4.20", 4.2], ["4,20", 4.2], [" 1 200 ", 1200], ["1 200,5", 1200.5], [".5", 0.5], ["-3", -3], ["0", 0]])("reads %j", (text, n) => {
    expect(parseNumber(text)).toBe(n);
  });
  it.each(["", "4,2x", "1,200.50", "1.2.3", "e5", "-", "Infinity"])("refuses %j", (text) => expect(parseNumber(text)).toBeNull());
});

describe("readValues", () => {
  const fields: Field[] = [
    { name: "name", label: "Name", required: true },
    { name: "kcal", label: "Calories", type: "number", min: 0 },
    { name: "code", label: "Currency", check: (t) => (t.length === 3 ? null : "Use three letters") },
  ];
  it("trims text, reads numbers and makes empty fields null", () => {
    expect(readValues(fields, { name: " Egg ", kcal: "143,5", code: "" })).toEqual({ values: { name: "Egg", kcal: 143.5, code: null } });
  });
  it("says what is wrong with each field", () => {
    expect(readValues(fields, { name: "  ", kcal: "-1", code: "EURO" })).toEqual({
      errors: { name: "Fill this in", kcal: "Enter 0 or more", code: "Use three letters" },
    });
  });
});

describe("lists", () => {
  it("know what comes before and after an item", () => {
    expect(neighbours(["a", "b", "c"], "b")).toEqual({ previous: "a", next: "c" });
    expect(neighbours(["a", "b", "c"], "a")).toEqual({ previous: null, next: "b" });
    expect(neighbours(["a", "b"], "gone")).toEqual({ previous: null, next: null });
    expect(neighbours([], "a")).toEqual({ previous: null, next: null });
  });
  it("search by words in any order, ignoring case and accents", () => {
    expect(matches("Crème fraîche, Corner Market", "market creme")).toBe(true);
    expect(matches("Crème fraîche", "creme egg")).toBe(false);
  });
  it("remember one state per page", () => {
    listState("a").search = "egg";
    expect([listState("a").search, listState("b").search]).toEqual(["egg", ""]);
  });
});

it("facts leaves out what is missing, but not zero", () => {
  const html = facts([["Fat", 0], ["Brand", null], ["Notes", ""], ["Name", "<b>"]]);
  expect(html).toContain("<dd>0</dd>");
  expect(html).not.toMatch(/Brand|Notes|<b>/);
});
