import { describe, expect, it } from "vitest";
import { nextSort, sortRows } from "./sort";

it("a column's name orders up, then down, then as the rows came", () => {
  expect([nextSort("", "3"), nextSort("3:asc", "3"), nextSort("3:desc", "3"), nextSort("1:desc", "3")]).toEqual(["3:asc", "3:desc", "", "3:asc"]);
});

describe("sortRows", () => {
  const rows = [
    { id: "a", n: 2, s: "item 10" },
    { id: "b", n: null, s: "Item 9" },
    { id: "c", n: 1, s: "" },
    { id: "d", n: 2, s: "apple" },
  ];
  const by = (sort: string): string => sortRows(rows, sort, (c) => (c === "n" ? (r) => r.n : c === "s" ? (r) => r.s : undefined)).map((r) => r.id).join("");
  it("keeps the rows as they came without a choice", () => expect([by(""), by("x:asc")]).toEqual(["abcd", "abcd"]));
  it("puts the blank ones last both ways, and ties stay in order", () => expect([by("n:asc"), by("n:desc")]).toEqual(["cadb", "adcb"]));
  it("orders words by their numbers and without case", () => expect(by("s:asc")).toBe("dbac"));
});
