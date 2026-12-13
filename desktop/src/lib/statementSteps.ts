import type { StepState } from "../ui/review";
import type { StatementDetail, StatementFailedFile, StatementSummary, StatementWaitingFile } from "./api";

/* How far each dropped file got, for the list, and what is decided and left in
   it, for its page. A file is what the user dropped; it holds one statement per
   account. A feed's statement has no file and stands alone. */

export const FILE_STEPS = ["Added", "Read", "Accounts", "Imported"] as const;

/** `reading`: dropped, and the server has not finished reading it. */
export type FileStage = "reading" | "failed" | "you" | "imported" | "ignored";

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
  /** Usable model readings of a PDF; null for a CSV, a feed or a file not staged. */
  readings: number | null;
  /** Keys of [ISSUES] the file has. */
  issues: string[];
  stage: FileStage;
  steps: StepState[];
  now: string;
  nowState: "failed" | "waiting" | "done" | "busy" | "";
  /** More about [now]: the strategy reading it, or why it failed. */
  detail: string;
  /** While a model reads it: since when, for the clock. */
  since: number | null;
  /** When it was dropped or last staged, for the order. */
  at: number;
  action: "open" | "check" | "import" | "retry" | null;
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

/** What can be wrong with a file, for the list's Issue filter. */
export const ISSUES: [key: string, words: string][] = [
  ["unread", "Not read"],
  ["cash", "Cash does not add up"],
  ["amount", "An entry has no amount"],
  ["account", "A new account"],
  ["blocked", "Entries cannot be imported"],
  ["duplicate", "Entries in another file"],
];

/** The warning the server gives when a PDF's entries do not reach its printed cash. */
export const CASH_OFF = "do not reconcile";

/** A file a model can read: a statement PDF (Firstrade), not a CSV or a feed. */
export const isPdfKey = (key: string): boolean => /\.pdf$/i.test(key);

function fileRow(key: string, statements: StatementSummary[]): FileRow {
  const first = statements[0];
  const sum = (f: (s: StatementSummary) => number): number => statements.reduce((n, s) => n + f(s), 0);
  const live = statements.filter((s) => s.status !== "ignored");
  const unread = statements.some((s) => s.parseError) || statements.every((s) => s.status === "error" && s.lineCount === 0);
  const left = sum((s) => (s.status === "ignored" ? 0 : s.pendingCount + s.errorCount));
  const failed = sum((s) => (s.status === "ignored" ? 0 : s.errorCount));
  const imported = sum((s) => s.importedCount);
  const newAccounts = new Set(live.filter((s) => !s.accountId).map((s) => s.accountNumber ?? s.id)).size;
  const rereading = statements.some((s) => s.reading);
  const stage: FileStage = rereading ? "reading" : unread ? "failed" : !live.length ? "ignored" : left ? "you" : "imported";
  const cashOff = live.some((s) => s.warnings.some((w) => w.includes(CASH_OFF)));
  const noAmount = sum((s) => (s.status === "ignored" ? 0 : (s.noAmountCount ?? 0)));

  const accounts: StepState = unread || !live.length ? "todo" : newAccounts && left ? "left" : "done";
  const importing: StepState = stage === "imported" ? "done" : stage === "you" ? (failed ? "failed" : "left") : "todo";
  const steps: StepState[] = ["done", rereading ? "busy" : unread ? "failed" : cashOff || noAmount ? "left" : "done", accounts, importing];

  const [now, nowState]: [string, FileRow["nowState"]] =
    stage === "reading"
      ? ["Being read again", "busy"]
      : stage === "failed"
        ? [first.parseError ? "Could not be read" : "Nothing could be read", "failed"]
        : stage === "ignored"
          ? ["Ignored", ""]
          : stage === "imported"
            ? [imported ? "Imported" : "Nothing to import", imported ? "done" : ""]
            : failed
              ? [`${count(failed, "entry", "entries")} cannot be imported yet`, "failed"]
              : noAmount
                ? [`${count(noAmount, "entry", "entries")} without an amount`, "waiting"]
                : cashOff
                  ? ["Cash does not add up", "waiting"]
                  : newAccounts
                    ? [`${count(left, "entry", "entries")}, ${count(newAccounts, "new account")}`, "waiting"]
                    : [`${count(left, "entry", "entries")} to import`, "waiting"];
  const action: FileRow["action"] = stage === "failed" ? "open" : stage !== "you" ? null : failed || newAccounts || cashOff || noAmount ? "check" : "import";
  const issues = [
    unread ? "unread" : "",
    cashOff ? "cash" : "",
    noAmount ? "amount" : "",
    newAccounts && left ? "account" : "",
    failed ? "blocked" : "",
    sum((s) => s.duplicateCount ?? 0) ? "duplicate" : "",
  ].filter(Boolean);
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
    readings: isPdfKey(key) ? Math.max(0, ...statements.map((s) => s.readings ?? 0)) : null,
    issues,
    stage,
    steps,
    now,
    nowState,
    detail: "",
    since: null,
    at: Math.max(...statements.map((s) => s.createdAt)),
    action,
  };
}

/** A file still being read: dropped, its statements not staged yet. A file
 *  dropped again under a name already read keeps its old statements while the
 *  new bytes are read. */
function readingRow(file: StatementWaitingFile, statements: StatementSummary[]): FileRow {
  const step = file.strategy ? `${file.strategy}${file.step && file.steps ? `, step ${Math.min(file.step, file.steps)} of ${file.steps}` : ""}` : "";
  return {
    key: file.path,
    name: file.name,
    source: file.source,
    institution: statements[0]?.institution ?? "",
    statements,
    period: periodOf(statements.map((s) => s.periodStart), statements.map((s) => s.periodEnd)),
    entries: statements.reduce((n, s) => n + s.lineCount, 0),
    left: 0,
    imported: 0,
    newAccounts: 0,
    readings: null,
    issues: [],
    stage: "reading",
    steps: ["done", "busy", "todo", "todo"],
    now: file.reading || !isPdfKey(file.path) ? "Being read" : "Waiting for its turn",
    nowState: "busy",
    detail: step,
    since: file.reading ? file.since : null,
    at: file.since,
    action: null,
  };
}

/** A file the server could not read: it lies in `failed/`, with why. */
function failedRow(file: StatementFailedFile): FileRow {
  return {
    key: file.path,
    name: file.name,
    source: file.source,
    institution: "",
    statements: [],
    period: "",
    entries: 0,
    left: 0,
    imported: 0,
    newAccounts: 0,
    readings: null,
    issues: ["unread"],
    stage: "failed",
    steps: ["done", "failed", "todo", "todo"],
    now: "Not read",
    nowState: "failed",
    detail: file.error ?? "",
    since: null,
    at: file.since,
    action: "retry",
  };
}

/** One row per file, the ones being read or needing the user first, then the
 *  newest. [reading] are the dropped files the server is still reading,
 *  [failed] the ones it could not read. */
export function fileRows(items: StatementSummary[], reading: StatementWaitingFile[] = [], failed: StatementFailedFile[] = []): FileRow[] {
  const groups = new Map<string, StatementSummary[]>();
  for (const s of items) {
    const key = s.sourcePath ?? `~${s.id}`;
    groups.set(key, [...(groups.get(key) ?? []), s]);
  }
  const waiting = new Map(reading.map((f) => [f.path, f]));
  const rows = [...groups].map(([key, statements]) => {
    const file = waiting.get(key);
    return file ? readingRow(file, statements) : fileRow(key, statements);
  });
  for (const file of reading) if (!groups.has(file.path)) rows.push(readingRow(file, []));
  rows.push(...failed.map(failedRow));
  const rank: Record<FileStage, number> = { reading: 0, failed: 0, you: 0, imported: 1, ignored: 2 };
  return rows.sort((a, b) => rank[a.stage] - rank[b.stage] || b.at - a.at);
}

export const needsUser = (row: FileRow): boolean => (row.stage === "failed" && row.statements.length > 0) || row.stage === "you";

/** A file that only lies in `failed/`: no statement, nothing to open. */
export const onlyFailed = (row: FileRow): boolean => row.action === "retry";

/** The accounts of a file: one per account number, however many statements feed it. */
export function accountGroups(details: StatementDetail[]): StatementDetail[][] {
  const groups = new Map<string, StatementDetail[]>();
  for (const d of details) {
    const key = `${d.statement.source}:${d.statement.accountNumber ?? d.statement.id}`;
    groups.set(key, [...(groups.get(key) ?? []), d]);
  }
  return [...groups.values()];
}
