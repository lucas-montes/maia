import { describe, expect, it, vi } from "vitest";
import type { MatchingPage, Receipt } from "./api";
import { decidedBy, receiptSteps } from "./receiptSteps";

vi.mock("../styles/review.css", () => ({}));

const reading = JSON.stringify({ merchant: "Corner Market", brand: "Corner", date: "2026-12-04", total: 5, currency: "EUR", items: [] });
const receipt = (more: Partial<Receipt> = {}): Receipt => ({ id: "r", uploadStatus: 2, parsed: true, parsedJson: reading, parseError: null, confirmedAt: null, corrected: false, ...more }) as Receipt;
const line = (name: string, matched: boolean, kind = "product") => ({ name, kind, matched: matched ? {} : null }) as MatchingPage["lines"][number];
const page = (more: Partial<MatchingPage> = {}): MatchingPage =>
  ({ read: true, readBy: "flash", checks: [], store: {}, storeSource: "auto", transactionId: "t", linkSource: "auto", recommendations: [], lines: [line("Egg", true)], effects: [], ...more }) as MatchingPage;
const states = (r: Receipt, p: MatchingPage | null): string => receiptSteps(r, p).map((s) => s.state).join(" ");

describe("receiptSteps", () => {
  it("says what is decided and what is left", () => {
    const steps = receiptSteps(receipt(), page({ lines: [line("Egg", true), line("Coffee", false), line("Bag", false, "bag")] }));
    expect(steps.map((s) => `${s.state}: ${s.title}. ${s.detail}`)).toEqual([
      "done: Read. By flash",
      "done: Shop and payment. Both: Rule",
      "left: 1 of 2 lines. 1 left: Coffee",
      "todo: Confirm. Files the picture and locks the receipt",
    ]);
  });

  it("names the shop and payment apart when different people decided", () => {
    expect(receiptSteps(receipt(), page({ linkSource: "manual" }))[1].detail).toBe("Shop: Rule. Payment: You");
    expect(receiptSteps(receipt(), page({ store: null, transactionId: null }))[1].detail).toBe("2 left: shop, payment");
  });

  it("asks to check a reading that does not add up", () => {
    const p = page({ checks: [{ name: "lines_total", status: "failed", detail: "the lines make 4.00" }, { name: "date", status: "failed", detail: "in the future" }] });
    expect(receiptSteps(receipt(), p)[0]).toMatchObject({ state: "left", detail: "Check Total: the lines make 4.00, +1 more" });
  });

  it("waits for the reading", () => {
    expect(states(receipt({ parsed: false, uploadStatus: 4 }), null)).toBe("busy todo todo todo");
    expect(states(receipt({ parsed: false, parseError: "no total" }), null)).toBe("failed todo todo todo");
    expect(states(receipt({ parsed: false }), null)).toBe("left todo todo todo");
  });

  it("has nothing left once it is confirmed", () => {
    const steps = receiptSteps(receipt({ confirmedAt: Date.UTC(2026, 11, 5, 12) }), page({ transactionId: null }));
    expect(steps.map((s) => s.state)).toEqual(["done", "todo", "done", "done"]);
    expect(steps[1].detail).toBe("1 left open: payment");
  });
});

it("says who decided", () => {
  expect([decidedBy("auto"), decidedBy("auto", true), decidedBy("ai"), decidedBy("manual"), decidedBy(null)]).toEqual(["Rule", "Remembered", "AI", "You", ""]);
});
