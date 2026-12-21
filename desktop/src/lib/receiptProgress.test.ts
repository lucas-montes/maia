import { describe, expect, test } from "vitest";
import type { Receipt, ReceiptIssue, ReceiptProgress } from "./api";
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
  reading: [], waiting: [], issues: { r1: [] }, ...over,
});
const issue = (code: string, severity: ReceiptIssue["severity"] = "open", over: Partial<ReceiptIssue> = {}): ReceiptIssue => ({ code, severity, detail: "", ...over });
const lines = (count: number) => issue("lines", "open", { count });

describe("a receipt's row", () => {
  test("is ready only when the server says nothing is open", () => {
    expect(receiptRow(receipt(), progress())).toMatchObject({ stage: "review", now: "Ready to confirm", action: "confirm", ready: true });
    expect(receiptRow(receipt(), null)).toMatchObject({ now: "To review", action: "check", ready: false });
  });

  test("names the first problem and counts the others", () => {
    const row = receiptRow(
      receipt({ transactionId: null }),
      progress({ issues: { r1: [issue("lines_total", "wrong", { detail: "lines make 2" }), issue("transaction"), lines(1), issue("not_read", "info", { fields: ["vat"] })] } }),
    );
    expect(row).toMatchObject({ now: "Total is off, +2 more", action: "check", steps: ["done", "you", "you", "todo"] });
    expect(row.detail).toBe("Total is off: lines make 2 · No transaction · 1 line without a product");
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

  test("a failed second read keeps the first reading, and is said beside it", () => {
    expect(receiptRow(receipt({ parseError: "gemma: rate limited" }), progress())).toMatchObject({ stage: "review", now: "Ready to confirm", detail: "Last read failed: gemma: rate limited", issues: ["reread"] });
  });

  test("a matching that failed is a fault, not an unknown store", () => {
    const row = receiptRow(receipt({ storeId: null }), progress({ issues: { r1: [issue("match_failed", "fault", { detail: "locked" })] } }));
    expect(row).toMatchObject({ now: "Matching failed", steps: ["done", "done", "bad", "todo"], detail: "Matching failed: locked" });
  });

  test("what only informs leaves it ready", () => {
    expect(receiptRow(receipt(), progress({ issues: { r1: [issue("not_read", "info", { fields: ["vat"] })] } }))).toMatchObject({ ready: true, issues: [] });
  });

  test("confirmed keeps saying what is still open", () => {
    const confirmed = receipt({ confirmedAt: 5 });
    expect(receiptRow(confirmed, null)).toMatchObject({ stage: "confirmed", now: "Confirmed", leftOpen: 0 });
    expect(receiptRow(confirmed, progress({ issues: { r1: [issue("transaction")] } }))).toMatchObject({ now: "Confirmed, no transaction", action: null, leftOpen: 1 });
    expect(receiptRow(confirmed, progress({ issues: { r1: [lines(2)] } }))).toMatchObject({ now: "Confirmed, 2 lines without a product", action: "check", leftOpen: 1 });
    expect(receiptRow(confirmed, progress({ issues: { r1: [issue("transaction"), lines(1)] } }))).toMatchObject({ now: "Confirmed, 2 open", leftOpen: 2, issues: ["transaction", "lines"] });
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
  const rows = receiptRows(items, progress({ reading: [{ id: "reading", elapsedMs: 0 }], waiting: ["first", "second"], issues: { r1: [], open: [issue("store")] } }));
  expect(rows.map((r) => r.receipt.id)).toEqual(["failed", "open", "r1", "reading", "first", "second", "done"]);
  expect(countStages(rows)).toEqual({ failed: 1, waiting: 3, review: 2, confirmed: 1 });
});

test("ordinals", () => {
  expect([1, 2, 3, 4, 11, 12, 21, 112].map(ordinal)).toEqual(["1st", "2nd", "3rd", "4th", "11th", "12th", "21st", "112th"]);
});

describe("a row's issues", () => {
  test("a receipt that could not be read", () => {
    expect(receiptRow(receipt({ ...unread, uploadStatus: 3, parseError: "timeout" }), progress()).issues).toEqual(["unread"]);
  });
});
