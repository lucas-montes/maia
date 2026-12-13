import { describe, expect, test } from "vitest";
import type { Receipt, ReceiptProgress } from "./api";
import { countStages, ordinal, receiptRow, receiptRows } from "./receiptProgress";

function receipt(over: Partial<Receipt> = {}): Receipt {
  return {
    id: "r1", localPath: "", remotePath: "receipt_pictures/r1.jpg", uploadStatus: 2, parsed: true,
    parsedJson: JSON.stringify({ merchant: "Lidl", date: "2026-12-01 10:00:00", total: 1, currency: "EUR", items: [] }),
    parseError: null, transactionId: "t1", archivedPath: null, archivedAt: null, createdAt: 1, updatedAt: 1,
    storeId: "s1", storeSource: "auto", linkSource: "auto", confirmedAt: null, corrected: false, readings: 1, ...over,
  };
}
const unread = { parsed: false, parsedJson: null, transactionId: null, storeId: null };
const progress = (over: Partial<ReceiptProgress> = {}): ReceiptProgress => ({
  reading: [], waiting: [], review: { r1: { failedChecks: [], unmatchedLines: 0 } }, ...over,
});

describe("a receipt's row", () => {
  test("is ready only when the server says nothing is open", () => {
    expect(receiptRow(receipt(), progress())).toMatchObject({ stage: "review", now: "Ready to confirm", action: "confirm", ready: true });
    expect(receiptRow(receipt(), null)).toMatchObject({ now: "To review", action: "check", ready: false });
  });

  test("names the first problem and counts the others", () => {
    const row = receiptRow(
      receipt({ transactionId: null }),
      progress({ review: { r1: { failedChecks: [{ name: "lines_total", status: "failed", detail: "lines make 2" }], unmatchedLines: 1 } } }),
    );
    expect(row).toMatchObject({ now: "Total is off, +2 more", action: "check", steps: ["done", "you", "you", "todo"] });
    expect(row.detail).toBe("Total: lines make 2 · No transaction · 1 line unmatched");
  });

  test("tells being read from waiting", () => {
    const r = receipt({ ...unread, uploadStatus: 4 });
    expect(receiptRow(r, progress({ reading: [{ id: "r1", elapsedMs: 14_300 }] })).now).toBe("Being read, 14 s");
    expect(receiptRow(r, progress({ waiting: ["x", "r1"] })).now).toBe("2nd in line");
    expect(receiptRow(r, null).now).toBe("Waiting to be read");
  });

  test("names the model a receipt is read by or waits for", () => {
    const r = receipt({ ...unread, uploadStatus: 4 });
    expect(receiptRow(r, progress({ reading: [{ id: "r1", elapsedMs: 1_000, model: "local" }] })).detail).toBe("By local");
    expect(receiptRow(r, progress({ waiting: ["r1"], waitingFor: { r1: "pro" } })).detail).toBe("Waiting for pro");
  });

  test("a failure can be read again when its picture is here", () => {
    const failed = { ...unread, uploadStatus: 3, parseError: "no model" };
    expect(receiptRow(receipt(failed), null)).toMatchObject({ stage: "failed", action: "read", detail: "no model" });
    expect(receiptRow(receipt({ ...failed, remotePath: null }), null)).toMatchObject({ stage: "failed", action: null });
  });

  test("a failed second read keeps the first reading to review", () => {
    expect(receiptRow(receipt({ uploadStatus: 3, parseError: "no model" }), progress()).stage).toBe("review");
  });

  test("confirmed without a transaction says so", () => {
    expect(receiptRow(receipt({ confirmedAt: 5, transactionId: null }), null)).toMatchObject({ stage: "confirmed", now: "Confirmed, no transaction", leftOpen: 1 });
  });

  test("confirmed keeps saying what is still open, and a cash payment waits for no transaction", () => {
    const cash = JSON.stringify({ merchant: "Lidl", date: "2026-12-01", total: 1, currency: "EUR", payment_method: "cash", items: [] });
    expect(receiptRow(receipt({ confirmedAt: 5, transactionId: null, parsedJson: cash }), null)).toMatchObject({ now: "Confirmed", leftOpen: 0 });
    const open = progress({ stillOpen: { r1: { transaction: false, products: 2 } } });
    expect(receiptRow(receipt({ confirmedAt: 5 }), open)).toMatchObject({ now: "Confirmed, 2 products to identify", action: "check", leftOpen: 1 });
    const both = progress({ stillOpen: { r1: { transaction: true, products: 1 } } });
    expect(receiptRow(receipt({ confirmedAt: 5, transactionId: null }), both)).toMatchObject({ now: "Confirmed, 2 open", leftOpen: 2 });
    expect(receiptRow(receipt({ transactionId: null, parsedJson: cash }), progress()).now).toBe("Ready to confirm");
  });
});

test("rows go from what needs you to what is done", () => {
  const items = [
    receipt({ id: "done", confirmedAt: 5 }),
    receipt({ id: "second", ...unread, uploadStatus: 4 }),
    receipt({ id: "first", ...unread, uploadStatus: 4 }),
    receipt({ id: "reading", ...unread, uploadStatus: 4 }),
    receipt({ id: "r1" }),
    receipt({ id: "open", storeId: null }),
    receipt({ id: "failed", ...unread, uploadStatus: 3 }),
  ];
  const rows = receiptRows(items, progress({ reading: [{ id: "reading", elapsedMs: 0 }], waiting: ["first", "second"] }));
  expect(rows.map((r) => r.receipt.id)).toEqual(["failed", "open", "r1", "reading", "first", "second", "done"]);
  expect(countStages(rows)).toEqual({ failed: 1, waiting: 3, review: 2, confirmed: 1 });
});

test("ordinals", () => {
  expect([1, 2, 3, 4, 11, 12, 21, 112].map(ordinal)).toEqual(["1st", "2nd", "3rd", "4th", "11th", "12th", "21st", "112th"]);
});

describe("a row's issues", () => {
  test("are the failed checks and what is open, as keys", () => {
    const row = receiptRow(
      receipt({ transactionId: null, storeId: null }),
      progress({ review: { r1: { failedChecks: [{ name: "lines_total", status: "failed", detail: "" }, { name: "odd", status: "failed", detail: "" }], unmatchedLines: 2 } } }),
    );
    expect(row.issues).toEqual(["lines_total", "check", "store", "transaction", "lines"]);
  });

  test("a cash receipt misses no transaction", () => {
    const cash = JSON.stringify({ merchant: "Lidl", date: "2026-12-01", total: 1, currency: "EUR", payment_method: "cash", items: [] });
    expect(receiptRow(receipt({ transactionId: null, parsedJson: cash }), progress()).issues).toEqual([]);
  });

  test("a receipt that could not be read, and a confirmed one left open", () => {
    expect(receiptRow(receipt({ ...unread, uploadStatus: 3, parseError: "timeout" }), progress()).issues).toEqual(["unread"]);
    const confirmed = receipt({ confirmedAt: 5, transactionId: null });
    expect(receiptRow(confirmed, progress({ stillOpen: { r1: { transaction: true, products: 2 } } })).issues).toEqual(["transaction", "products"]);
  });
});
