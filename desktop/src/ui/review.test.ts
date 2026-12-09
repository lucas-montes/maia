import { describe, expect, it, vi } from "vitest";
import { afterThis, jsonHtml, placeIn, progressHtml, reached } from "./review";

vi.mock("../styles/review.css", () => ({}));

describe("placeIn", () => {
  it("goes through what needs the user", () => {
    expect(placeIn("b", ["a", "b", "c"], ["x", "b"])).toEqual({ place: "2 of 3 that need you", previous: "a", next: "c" });
    expect(placeIn("a", ["a"], []).place).toBe("1 of 1 that needs you");
  });
  it("goes through the list for one that does not", () => {
    expect(placeIn("x", ["a"], ["w", "x", "y"])).toEqual({ place: "", previous: "w", next: "y" });
    expect(placeIn("x", ["a"], [])).toEqual({ place: "", previous: null, next: null });
  });
});

it("afterThis is the next one, then one before, then nothing", () => {
  expect([afterThis("b", ["a", "b", "c"]), afterThis("c", ["a", "b", "c"]), afterThis("a", ["a"]), afterThis("x", ["a"])]).toEqual(["c", "a", null, "a"]);
});

describe("jsonHtml", () => {
  const marked = (html: string): string => [...html.matchAll(/<mark>(.*?)<\/mark>/g)].map((m) => m[1].replace(/<[^>]+>/g, "").replace(/&quot;/g, '"').trim()).join(" ");
  const value = { merchant: "<b>", items: [{ name: "Egg", tags: [1, 2] }, { name: "Coffee" }], vat: [{ rate: 5 }] };
  it("marks one entry, and only in the list asked for", () => {
    expect(marked(jsonHtml(value, "items", 1))).toBe('{ "name": "Coffee" }');
    expect(marked(jsonHtml(value, "items", 0))).toBe('{ "name": "Egg", "tags": [ 1, 2 ] },');
    expect(marked(jsonHtml(value))).toBe("");
  });
  it("escapes what it shows", () => expect(jsonHtml(value)).not.toContain("<b>"));
});

it("progress says each step in words", () => {
  expect(progressHtml(["Sent", "Read"], ["done", "failed"])).toContain('aria-label="Sent: done, Read: failed"');
});

it("reached is the last step done, whatever is open before it", () => {
  expect([reached(["done", "done", "left", "todo"]), reached(["done", "done", "todo", "done"]), reached(["todo", "todo"]), reached(["done", "failed"])]).toEqual([1, 3, -1, 0]);
});
