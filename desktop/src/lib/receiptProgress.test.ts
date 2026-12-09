import { describe, expect, test } from "vitest";
import type { Receipt, ReceiptProgress } from "./api";
import { countStages, ordinal, pageNumbers, pageOf, receiptRow, receiptRows } from "./receiptProgress";

function receipt(over: Partial<Receipt> = {}): Receipt {
  return {
    id: "r1", localPath: "", remotePath: "receipt_pictures/r1.jpg", uploadStatus: 2, parsed: true,
    parsedJson: JSON.stringify({ merchant: "Lidl", date: "2026-12-01 10:00:00", total: 1, currency: "EUR", items: [] }),
    parseError: null, transactionId: "t1", archivedPath: null, archivedAt: null, createdAt: 1, updatedAt: 1,
    storeId: "s1", storeSource: "auto", linkSource: "auto", confirmedAt: null, corrected: false, ...over,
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

  test("a failure can be read again when its picture is here", () => {
    const failed = { ...unread, uploadStatus: 3, parseError: "no model" };
    expect(receiptRow(receipt(failed), null)).toMatchObject({ stage: "failed", action: "read", detail: "no model" });
    expect(receiptRow(receipt({ ...failed, remotePath: null }), null)).toMatchObject({ stage: "failed", action: null });
  });

  test("a failed second read keeps the first reading to review", () => {
    expect(receiptRow(receipt({ uploadStatus: 3, parseError: "no model" }), progress()).stage).toBe("review");
  });

  test("confirmed without a transaction says so", () => {
    expect(receiptRow(receipt({ confirmedAt: 5, transactionId: null }), null)).toMatchObject({ stage: "confirmed", now: "Confirmed, no transaction" });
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

describe("pages", () => {
  const rows = Array.from({ length: 60 }, (_, i) => i + 1);
  test("cut the rows and keep their numbers", () => {
    expect(pageOf(rows, 2)).toMatchObject({ page: 2, pages: 3, first: 26 });
    expect(pageOf(rows, 3).rows).toEqual(rows.slice(50));
  });
  test("a page past the end is the last one", () => {
    expect(pageOf(rows, 9).page).toBe(3);
    expect(pageOf([], 2)).toMatchObject({ page: 1, pages: 1, rows: [] });
  });
  test("numbers show the ends, the neighbours and the gaps", () => {
    expect(pageNumbers(1, 3)).toEqual([1, 2, 3]);
    expect(pageNumbers(5, 10)).toEqual([1, null, 4, 5, 6, null, 10]);
    expect(pageNumbers(4, 10)).toEqual([1, 2, 3, 4, 5, null, 10]);
  });
});

test("ordinals", () => {
  expect([1, 2, 3, 4, 11, 12, 21, 112].map(ordinal)).toEqual(["1st", "2nd", "3rd", "4th", "11th", "12th", "21st", "112th"]);
});
