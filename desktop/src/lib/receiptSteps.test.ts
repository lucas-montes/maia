import { expect, it } from "vitest";
import type { ReceiptEffect } from "./api";
import { changesMade, decidedBy } from "./receiptSteps";

it("names who decided", () => {
  expect([decidedBy("auto"), decidedBy("auto", true), decidedBy("ai"), decidedBy("manual"), decidedBy(null)]).toEqual(["Rule", "Remembered", "AI", "You", ""]);
});

it("counts the changes that still stand", () => {
  expect(changesMade([{ undoneAt: null }, { undoneAt: 5 }, { undoneAt: null }] as ReceiptEffect[])).toBe(2);
});
