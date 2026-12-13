import { describe, expect, it, vi } from "vitest";
import type { StatementSummary } from "./api";
import { fileRows, needsUser, onlyFailed, periodOf } from "./statementSteps";

vi.mock("../styles/review.css", () => ({}));

const summary = (id: string, more: Partial<StatementSummary> = {}): StatementSummary => ({
  id, source: "credit_agricole", institution: "Crédit Agricole", accountName: `Account ${id}`, accountNumber: id, accountId: "a", resolvedAccountName: null, currencyCode: "EUR",
  periodStart: "2026-11-01", periodEnd: "2026-11-30", openingBalance: null, closingBalance: null, status: "staged", warnings: [], parseError: null, createdAt: 1, updatedAt: 1,
  lineCount: 4, pendingCount: 3, importedCount: 0, errorCount: 0, sourcePath: "/x/november.csv", ...more,
});
const row = (...items: StatementSummary[]) => fileRows(items)[0];

describe("fileRows", () => {
  it("makes one row per file", () => {
    const rows = fileRows([summary("1"), summary("2", { periodEnd: "2026-12-31" }), summary("3", { sourcePath: null })]);
    expect(rows.map((r) => [r.key, r.name, r.entries])).toEqual([["/x/november.csv", "november.csv", 8], ["~3", "Crédit Agricole, Account 3", 4]]);
    expect(rows[0].period).toMatch(/Nov.*Dec.*2026/);
  });

  it("says what comes next", () => {
    const say = (r: ReturnType<typeof row>) => [r.stage, r.steps.join(" "), r.now, r.action];
    expect(say(row(summary("1")))).toEqual(["you", "done done done left", "3 entries to import", "import"]);
    expect(say(row(summary("1", { accountId: null })))).toEqual(["you", "done done left left", "3 entries, 1 new account", "check"]);
    expect(say(row(summary("1", { errorCount: 1 })))).toEqual(["you", "done done done failed", "1 entry cannot be imported yet", "check"]);
    expect(say(row(summary("1", { parseError: "bad header", lineCount: 0, pendingCount: 0 })))).toEqual(["failed", "done failed todo todo", "Could not be read", "open"]);
    expect(say(row(summary("1", { pendingCount: 0, importedCount: 4 })))).toEqual(["imported", "done done done done", "Imported", null]);
    expect(say(row(summary("1", { status: "ignored" })))).toEqual(["ignored", "done done todo todo", "Ignored", null]);
  });

  it("puts what needs the user first", () => {
    const rows = fileRows([summary("1", { sourcePath: "/a", pendingCount: 0, createdAt: 9 }), summary("2", { sourcePath: "/b" })]);
    expect(rows.map((r) => r.key)).toEqual(["/b", "/a"]);
  });

  it("shows a dropped file while it is being read, then under the same key", () => {
    const dropped = { path: "/dump/firstrade/sept.pdf", name: "sept.pdf", source: "firstrade", since: 5 };
    const [reading, other] = fileRows([summary("1", { pendingCount: 0, importedCount: 4 })], [dropped]);
    expect([reading.key, reading.name, reading.stage, reading.steps.join(" "), reading.now, reading.action, reading.statements]).toEqual(["/dump/firstrade/sept.pdf", "sept.pdf", "reading", "done busy todo todo", "Waiting for its turn", null, []]);
    expect(reading.since).toBeNull();
    expect(other.key).toBe("/x/november.csv");
    // Once staged, its statements carry the dropped path, so the row keeps its key.
    expect(fileRows([summary("1", { sourcePath: dropped.path })]).map((r) => [r.key, r.stage])).toEqual([[dropped.path, "you"]]);
  });

  it("says which strategy reads a dropped PDF, at which step, and since when", () => {
    const [row] = fileRows([], [{ path: "/d/a.pdf", name: "a.pdf", source: "firstrade", since: 7, reading: true, strategy: "Usual models", step: 2, steps: 2 }]);
    expect([row.now, row.detail, row.since]).toEqual(["Being read", "Usual models, step 2 of 2", 7]);
  });

  it("lists a file that could not be read, with why, to read again", () => {
    const rows = fileRows([summary("1")], [], [{ path: "/failed/firstrade/jul.pdf", name: "jul.pdf", source: "firstrade", since: 9, error: "timed out" }]);
    const failed = rows.find((r) => r.key === "/failed/firstrade/jul.pdf")!;
    expect([failed.stage, failed.now, failed.detail, failed.action, failed.issues, failed.steps.join(" ")]).toEqual(["failed", "Not read", "timed out", "retry", ["unread"], "done failed todo todo"]);
    expect(onlyFailed(failed)).toBe(true);
    expect(needsUser(failed)).toBe(false);
  });

  it("puts a statement read again among the files being read", () => {
    const r = row(summary("1", { reading: true, sourcePath: "/x/a.pdf" }));
    expect([r.stage, r.now, r.action]).toEqual(["reading", "Being read again", null]);
  });

  it("names what is wrong with a file, and counts a PDF's readings", () => {
    const r = row(summary("1", { sourcePath: "/x/a.pdf", accountId: null, warnings: ["PDF totals do not reconcile: off by 3"], noAmountCount: 1, duplicateCount: 2, readings: 2 }));
    expect(r.issues).toEqual(["cash", "amount", "account", "duplicate"]);
    expect([r.now, r.action, r.readings, r.steps[1]]).toEqual(["1 entry without an amount", "check", 2, "left"]);
    expect(row(summary("1")).readings).toBeNull();
  });

  it("keeps a file dropped again under an old name as one row, being read", () => {
    const rows = fileRows([summary("1")], [{ path: "/x/november.csv", name: "november.csv", source: "credit_agricole", since: 5 }]);
    expect(rows.map((r) => [r.key, r.stage, r.entries])).toEqual([["/x/november.csv", "reading", 4]]);
  });
});

it("periodOf skips what is missing", () => {
  expect(periodOf([null], ["2026-01-01"])).toBe("");
});

