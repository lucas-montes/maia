import { describe, expect, it } from "vitest";
import { headState, prune, tick } from "./selection";

const order = ["a", "b", "c", "d", "e"];

describe("tick", () => {
  it("ticks and unticks one row", () => {
    const s = new Set<string>();
    tick(s, order, "b", true, null, false);
    expect([...s]).toEqual(["b"]);
    tick(s, order, "b", false, "b", false);
    expect([...s]).toEqual([]);
  });

  it("with shift, ticks every row between the last one and this one, either way", () => {
    const s = new Set<string>();
    const anchor = tick(s, order, "d", true, null, false);
    tick(s, order, "b", true, anchor, true);
    expect([...s].sort()).toEqual(["b", "c", "d"]);
    tick(s, order, "c", false, "b", true);
    expect([...s]).toEqual(["d"]);
  });

  it("without an anchor in view, shift ticks only the row", () => {
    const s = new Set<string>();
    tick(s, order, "c", true, "gone", true);
    expect([...s]).toEqual(["c"]);
  });
});

it("prune drops rows that can no longer be acted on", () => {
  const s = new Set(["a", "b", "c"]);
  prune(s, new Set(["b", "x"]));
  expect([...s]).toEqual(["b"]);
});

it("headState says all, some or none of the rows given", () => {
  const s = new Set(["a", "b"]);
  expect([headState(s, ["a", "b"]), headState(s, ["a", "c"]), headState(s, ["c"]), headState(s, [])]).toEqual(["all", "some", "none", "none"]);
});
