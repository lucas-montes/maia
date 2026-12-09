import type { Step, StepState } from "../ui/review";
import type { ImportPreview, StatementDetail, StatementSummary } from "./api";
import { extractedBy, parsedRowsSummary, reviewEmptiness, selectableLineIds } from "./statementReview";

/* How far each dropped file got, for the list, and what is decided and left in
   it, for its page. A file is what the user dropped; it holds one statement per
   account. A feed's statement has no file and stands alone. */

export const FILE_STEPS = ["Added", "Read", "Accounts", "Imported"] as const;

export type FileStage = "failed" | "you" | "imported" | "ignored";

export interface FileRow {
  /** The file's path, or `~<statement id>` for a feed's statement. */
  key: string;
  name: string;
  source: string;
  institution: string;
  statements: StatementSummary[];
  period: string;
  entries: number;
  /** Entries still to import, failed ones included. */
  left: number;
  imported: number;
  /** Accounts the import would create. */
  newAccounts: number;
  stage: FileStage;
  steps: StepState[];
  now: string;
  nowState: "failed" | "waiting" | "done" | "";
  action: "open" | "check" | "import" | null;
}

const count = (n: number, one: string, many = `${one}s`): string => `${n.toLocaleString()} ${n === 1 ? one : many}`;

export function basename(path: string): string {
  return path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? path;
}

/** `1 Nov – 30 Nov 2026` from the statements' own periods. */
export function periodOf(starts: (string | null)[], ends: (string | null)[]): string {
  const valid = (xs: (string | null)[]): string[] => xs.filter((x): x is string => !!x && /^\d{4}-\d{2}-\d{2}/.test(x)).sort();
  const ends_ = valid(ends);
  const [from, to] = [valid(starts)[0], ends_[ends_.length - 1]];
  if (!from || !to) return "";
  const day = (s: string, year: boolean): string => new Date(`${s.slice(0, 10)}T12:00:00`).toLocaleDateString(undefined, { day: "numeric", month: "short", ...(year ? { year: "numeric" } : {}) });
  return `${day(from, from.slice(0, 4) !== to.slice(0, 4))} – ${day(to, true)}`;
}

function fileRow(key: string, statements: StatementSummary[]): FileRow {
  const first = statements[0];
  const sum = (f: (s: StatementSummary) => number): number => statements.reduce((n, s) => n + f(s), 0);
  const live = statements.filter((s) => s.status !== "ignored");
  const unread = statements.some((s) => s.parseError) || statements.every((s) => s.status === "error" && s.lineCount === 0);
  const left = sum((s) => (s.status === "ignored" ? 0 : s.pendingCount + s.errorCount));
  const failed = sum((s) => (s.status === "ignored" ? 0 : s.errorCount));
  const imported = sum((s) => s.importedCount);
  const newAccounts = new Set(live.filter((s) => !s.accountId).map((s) => s.accountNumber ?? s.id)).size;
  const stage: FileStage = unread ? "failed" : !live.length ? "ignored" : left ? "you" : "imported";

  const accounts: StepState = unread || !live.length ? "todo" : newAccounts && left ? "left" : "done";
  const importing: StepState = stage === "imported" ? "done" : stage === "you" ? (failed ? "failed" : "left") : "todo";
  const steps: StepState[] = ["done", unread ? "failed" : "done", accounts, importing];

  const [now, nowState]: [string, FileRow["nowState"]] =
    stage === "failed"
      ? [first.parseError ? "Could not be read" : "Nothing could be read", "failed"]
      : stage === "ignored"
        ? ["Ignored", ""]
        : stage === "imported"
          ? [imported ? "Imported" : "Nothing to import", imported ? "done" : ""]
          : failed
            ? [`${count(failed, "entry", "entries")} cannot be imported yet`, "failed"]
            : newAccounts
              ? [`${count(left, "entry", "entries")}, ${count(newAccounts, "new account")}`, "waiting"]
              : [`${count(left, "entry", "entries")} to import`, "waiting"];
  const action: FileRow["action"] = stage === "failed" ? "open" : stage !== "you" ? null : failed || newAccounts ? "check" : "import";
  return {
    key,
    name: key.startsWith("~") ? `${first.institution}, ${first.accountName}` : basename(key),
    source: first.source,
    institution: first.institution,
    statements,
    period: periodOf(statements.map((s) => s.periodStart), statements.map((s) => s.periodEnd)),
    entries: sum((s) => s.lineCount),
    left,
    imported,
    newAccounts,
    stage,
    steps,
    now,
    nowState,
    action,
  };
}

/** One row per file, the ones that need the user first, then the newest. */
export function fileRows(items: StatementSummary[]): FileRow[] {
  const groups = new Map<string, StatementSummary[]>();
  for (const s of items) {
    const key = s.sourcePath ?? `~${s.id}`;
    groups.set(key, [...(groups.get(key) ?? []), s]);
  }
  const rank: Record<FileStage, number> = { failed: 0, you: 0, imported: 1, ignored: 2 };
  const newest = (r: FileRow): number => Math.max(...r.statements.map((s) => s.createdAt));
  return [...groups].map(([key, statements]) => fileRow(key, statements)).sort((a, b) => rank[a.stage] - rank[b.stage] || newest(b) - newest(a));
}

export const needsUser = (row: FileRow): boolean => row.stage === "failed" || row.stage === "you";

/** The accounts of a file: one per account number, however many statements feed it. */
export function accountGroups(details: StatementDetail[]): StatementDetail[][] {
  const groups = new Map<string, StatementDetail[]>();
  for (const d of details) {
    const key = `${d.statement.source}:${d.statement.accountNumber ?? d.statement.id}`;
    groups.set(key, [...(groups.get(key) ?? []), d]);
  }
  return [...groups.values()];
}

/** What is decided in a file, by whom, and what is left. */
export function fileSteps(details: StatementDetail[], preview: ImportPreview | null, selected: Set<string>): Step[] {
  const statements = details.map((d) => d.statement);
  const lines = details.flatMap((d) => d.lines);
  const live = details.filter((d) => d.statement.status !== "ignored");
  const broken = statements.find((s) => s.parseError);
  const warnings = statements.flatMap((s) => s.warnings);
  const how = [parsedRowsSummary(statements[0]?.parsed), extractedBy(statements[0]?.parsed) ? `by ${extractedBy(statements[0].parsed)}` : ""].filter(Boolean).join(", ");
  const read: Step = broken
    ? { state: "failed", title: "Not read", detail: broken.parseError ?? "" }
    : { state: "done", title: "Read", detail: [`${count(lines.length, "entry", "entries")}`, how, warnings.length ? count(warnings.length, "warning") : ""].filter(Boolean).join(", ") };

  const groups = accountGroups(live);
  const name = (g: StatementDetail[]): string => g[0].statement.resolvedAccountName ?? g[0].statement.accountName;
  const unknown = groups.filter((g) => !g[0].statement.accountId);
  const accounts: Step = !groups.length
    ? { state: "todo", title: "Accounts", detail: "Ignored" }
    : unknown.length
      ? { state: "left", title: `${groups.length - unknown.length} of ${count(groups.length, "account")} known`, detail: `New: ${unknown.map(name).join(", ")}. The import creates ${unknown.length === 1 ? "it" : "them"}` }
      : { state: "done", title: groups.length === 1 ? "Account known" : `${groups.length} accounts known`, detail: groups.map(name).join(", ") };

  const selectable = selectableLineIds(live);
  const emptiness = reviewEmptiness(live);
  const blocked = preview?.totals.errors ?? lines.filter((l) => l.status === "error").length;
  const ticked = [...selected].filter((id) => selectable.has(id)).length;
  const entries: Step = !selectable.size
    ? { state: "done", title: "Entries", detail: emptiness.duplicates && !lines.some((l) => l.status === "imported") ? `Every entry duplicates another file` : "Nothing left to import" }
    : blocked
      ? { state: "left", title: `${ticked} of ${selectable.size} ticked`, detail: `${count(blocked, "entry", "entries")} cannot be imported yet` }
      : { state: ticked ? "done" : "left", title: `${ticked} of ${selectable.size} ticked`, detail: ticked ? "Types and categories as shown" : "Tick what to import" };

  const imported = lines.filter((l) => l.status === "imported").length;
  const importing: Step = !live.length
    ? { state: "todo", title: "Ignored", detail: "Nothing from it is imported" }
    : !selectable.size
      ? { state: imported ? "done" : "todo", title: imported ? "Imported" : "Import", detail: imported ? count(imported, "entry", "entries") : "Nothing to import" }
      : { state: "todo", title: "Import", detail: preview ? `Makes ${count(preview.totals.transactions, "transaction")}` : imported ? `${imported} imported so far` : "Books the ticked entries" };
  return [read, accounts, entries, importing];
}
