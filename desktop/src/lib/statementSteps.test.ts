import { describe, expect, it, vi } from "vitest";
import type { StatementDetail, StatementLine, StatementSummary } from "./api";
import { fileRows, fileSteps, periodOf } from "./statementSteps";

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
    expect([reading.key, reading.name, reading.stage, reading.steps.join(" "), reading.now, reading.action, reading.statements]).toEqual(["/dump/firstrade/sept.pdf", "sept.pdf", "reading", "done busy todo todo", "Being read", null, []]);
    expect(other.key).toBe("/x/november.csv");
    // Once staged, its statements carry the dropped path, so the row keeps its key.
    expect(fileRows([summary("1", { sourcePath: dropped.path })]).map((r) => [r.key, r.stage])).toEqual([[dropped.path, "you"]]);
  });

  it("keeps a file dropped again under an old name as one row, being read", () => {
    const rows = fileRows([summary("1")], [{ path: "/x/november.csv", name: "november.csv", source: "credit_agricole", since: 5 }]);
    expect(rows.map((r) => [r.key, r.stage, r.entries])).toEqual([["/x/november.csv", "reading", 4]]);
  });
});

it("periodOf skips what is missing", () => {
  expect(periodOf([null], ["2026-01-01"])).toBe("");
});

describe("fileSteps", () => {
  const line = (id: string, status = "pending"): StatementLine => ({ id, sourceRef: null, postedAt: 0, description: id, amount: -1, currencyCode: "EUR", balanceAfter: null, categoryHint: null, lineKind: "entry", suggestedType: null, suggestedCategory: null, metadata: null, status, transactionId: null, importError: null, duplicateOf: null });
  const detail = (id: string, lines: StatementLine[], more: Partial<StatementSummary> = {}): StatementDetail => ({ statement: { ...summary(id, more), storedPath: null, sourcePath: "/x", parsed: { rowsRead: 3, rowsKept: 3, rowsSkipped: 0 } }, lines, matches: [] });
  const say = (steps: ReturnType<typeof fileSteps>) => steps.map((s) => `${s.state}: ${s.title}. ${s.detail}`);

  it("says what is decided and left", () => {
    const details = [detail("1", [line("a"), line("b"), line("c", "duplicate")], { resolvedAccountName: "Everyday" }), detail("2", [line("d")], { accountId: null, accountName: "Savings" })];
    expect(say(fileSteps(details, null, new Set(["a", "d"])))).toEqual([
      "done: Read. 4 entries, 3 rows read · 3 kept · 0 skipped",
      "left: 1 of 2 accounts known. New: Savings. The import creates it",
      "done: 2 of 3 ticked. Types and categories as shown",
      "todo: Import. Books the ticked entries",
    ]);
  });

  it("names what blocks the import", () => {
    expect(fileSteps([detail("1", [line("a", "error")])], null, new Set())[2]).toMatchObject({ state: "left", detail: "1 entry cannot be imported yet" });
  });

  it("is done once everything is imported", () => {
    expect(say(fileSteps([detail("1", [line("a", "imported")])], null, new Set())).slice(2)).toEqual(["done: Entries. Nothing left to import", "done: Imported. 1 entry"]);
  });
});
