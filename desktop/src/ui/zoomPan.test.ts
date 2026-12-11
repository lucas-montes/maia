import { describe, expect, test } from "vitest";
import { clamp, FIT, MAX_SCALE, panBy, zoomAt } from "./zoomPan";

// A tall receipt in a box as wide as it: 300 × 900 shown in 300 × 400.
const s = { boxW: 300, boxH: 400, imgW: 300, imgH: 900 };

describe("zooming into the picture where it stands", () => {
  test("the point under the pointer stays put", () => {
    const v = zoomAt(FIT, 2, 150, 100, s);
    expect(v).toEqual({ scale: 2, x: -150, y: -100 });
    // That point of the picture, (150, 100) at scale 1, is at (150, 100) still.
    expect([150 * v.scale + v.x, 100 * v.scale + v.y]).toEqual([150, 100]);
  });

  test("never smaller than fitting the width, never past the most", () => {
    expect(zoomAt(FIT, 0.5, 10, 10, s)).toEqual(FIT);
    expect(zoomAt({ scale: 6, x: 0, y: 0 }, 4, 0, 0, s).scale).toBe(MAX_SCALE);
  });

  test("a drag moves it, but no edge comes inside the box", () => {
    expect(panBy(FIT, 0, -200, s)).toEqual({ scale: 1, x: 0, y: -200 });
    expect(panBy(FIT, 50, 100, s)).toEqual(FIT);
    expect(panBy(FIT, 0, -5000, s)).toEqual({ scale: 1, x: 0, y: -500 });
    expect(panBy({ scale: 2, x: 0, y: 0 }, -1000, 0, s)).toEqual({ scale: 2, x: -300, y: 0 });
  });

  test("a picture smaller than its box stays at its top left", () => {
    expect(clamp({ scale: 1, x: -40, y: -40 }, { boxW: 300, boxH: 400, imgW: 300, imgH: 200 })).toEqual(FIT);
  });
});
