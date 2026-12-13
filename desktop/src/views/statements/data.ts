import { api, isEnvelopeFailure, unwrapList, type FinanceAccountRoot, type StatementDetail, type StatementFeedStatus, type StatementImportBatchEntry, type StatementFailedFile, type StatementSummary, type StatementWaitingFile } from "../../lib/api";
import { aiApi, logicLabel, strategyChoices, strategyMenu, type StrategyChoice } from "../../lib/aiSetup";
import { confirmDialog, toast } from "../../lib/overlay";
import { openMenu } from "../../ui/menu";
import { selectableLineIds } from "../../lib/statementReview";
import { fileRows, needsUser, type FileRow } from "../../lib/statementSteps";
import { listState } from "../../ui/listState";

/* Every dropped file, and what can be done to one, for the list and the page alike. */

let items: StatementSummary[] = [];
/** Dropped files the server is still reading. */
let reading: StatementWaitingFile[] = [];
/** Files the server could not read. */
let failed: StatementFailedFile[] = [];

export const SOURCES: [string, string][] = [
  ["credit_agricole", "Crédit Agricole"],
  ["trading212", "Trading 212"],
  ["firstrade", "Firstrade"],
];

export async function loadFiles(): Promise<FileRow[]> {
  const res = await api.listStatements();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  items = res.data.items ?? [];
  reading = res.data.reading ?? [];
  failed = res.data.failed ?? [];
  const source = listState("statements").filters.source ?? "";
  return fileRows(items, reading, failed).filter((row) => !source || row.source === source);
}

/** The files that need the user, in the list's order. */
export function waitingKeys(): string[] {
  return fileRows(items).filter(needsUser).map((row) => row.key);
}

/** Every statement of a file, with its entries and transfers. */
export async function loadFile(key: string): Promise<StatementDetail[] | null> {
  if (key.startsWith("~")) {
    const res = await api.getStatement(key.slice(1));
    if (!res.success) throw new Error(res.error ?? "no answer");
    return res.data ? [res.data] : null;
  }
  const res = await api.getStatementFile(key);
  if (!res.success) throw new Error(res.error ?? "no answer");
  const statements = res.data?.statements ?? [];
  return statements.length ? statements : null;
}

export async function loadFeed(): Promise<StatementFeedStatus | null> {
  const res = await api.listStatementFeeds().catch(() => null);
  return res?.success ? (res.data?.items.find((f) => f.provider === "trading212") ?? null) : null;
}

export interface Account {
  id: string;
  name: string;
  type: string;
}

export async function loadAccounts(): Promise<{ accounts: Account[]; roots: FinanceAccountRoot[] }> {
  const [a, r] = await Promise.all([api.listAccounts().catch(() => null), api.listAccountRoots().catch(() => null)]);
  const list = <T>(res: unknown): T[] => (res && !isEnvelopeFailure(res as never) ? (unwrapList(res as never) as T[]) : []);
  return { accounts: list<Account>(a), roots: list<FinanceAccountRoot>(r) };
}

function say(failed: string, error: unknown): false {
  toast(`${failed}: ${error instanceof Error ? error.message : (error ?? "no answer")}`, "err");
  return false;
}

/** Imports everything a file offers as the parser suggested it, from the list. */
export async function importAll(key: string): Promise<boolean> {
  try {
    const details = await loadFile(key);
    if (!details) return say("Not imported", "the file has no statements any more");
    const ids = selectableLineIds(details.filter((d) => d.statement.status !== "ignored"));
    const batch: StatementImportBatchEntry[] = details
      .map((d) => ({ id: d.statement.id, lines: d.lines.filter((l) => ids.has(l.id)).map((l) => ({ id: l.id, action: "import" as const })), autoLink: true }))
      .filter((entry) => entry.lines.length);
    if (!batch.length) return say("Not imported", "nothing left to import");
    const res = await api.importStatements(batch);
    if (!res.success) return say("Not imported", res.error);
    toast(`${ids.size} ${ids.size === 1 ? "entry" : "entries"} imported`, "ok");
    return true;
  } catch (e) {
    return say("Not imported", e);
  }
}

export async function scanFolders(): Promise<boolean> {
  try {
    const res = await api.scanStatements();
    if (!res.success) return say("Not looked", res.error);
    toast("Looked for new files", "ok");
    return true;
  } catch (e) {
    return say("Not looked", e);
  }
}

export async function readFeed(): Promise<boolean> {
  try {
    const res = await api.syncStatementFeed("trading212");
    if (!res.success) return say("Trading 212 was not read", res.error);
    toast("Trading 212 read", "ok");
    return true;
  } catch (e) {
    return say("Trading 212 was not read", e);
  }
}

const asBase64 = (file: File): Promise<string> =>
  new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const text = String(reader.result ?? "");
      resolve(text.slice(text.indexOf(",") + 1));
    };
    reader.onerror = () => reject(new Error(`could not read ${file.name}`));
    reader.readAsDataURL(file);
  });

/** The strategies that read statement PDFs; [] without the server. */
export async function statementStrategies(): Promise<StrategyChoice[]> {
  try {
    return strategyChoices(await aiApi.strategies(), "statement");
  } catch {
    return [];
  }
}

/** Opens Read ▾ under `anchor`: the strategy chosen, or null. */
export async function pickStatementStrategy(anchor: HTMLElement, choices?: StrategyChoice[]): Promise<StrategyChoice | null> {
  const all = choices ?? (await statementStrategies());
  if (!all.length) {
    toast("No strategy reads statements: add one in Settings › Models & pipelines", "err");
    return null;
  }
  const id = await openMenu(anchor, strategyMenu(all, "reads new statements"), "Read with");
  return all.find((c) => c.id === id) ?? null;
}

/** Reads the PDF statements of [rows] again with [strategy], after one
 *  question when there are many. A new reading is staged only when it adds up
 *  better, never over your fixes. */
export function readFilesWith(rows: FileRow[], strategy: StrategyChoice): Promise<boolean> {
  return readStatementsWith(
    rows.flatMap((r) => r.statements.filter((s) => s.status !== "ignored").map((s) => s.id)),
    rows.length,
    strategy,
  );
}

/** Reads statements again with [strategy]; [files] is how many files they
 *  come from, to ask first when there are many. */
export async function readStatementsWith(ids: string[], files: number, strategy: StrategyChoice): Promise<boolean> {
  if (!ids.length) return false;
  if (files > 1 && !(await confirmDialog(`Read ${files} files with ${strategy.name}?`, `${logicLabel(strategy.logic)}. Every answer is kept to compare; a new reading is staged only when it adds up better, never over your fixes.`, "Read"))) return false;
  const refused: string[] = [];
  for (const id of ids) {
    try {
      const res = await api.readStatementAgain(id, strategy.id);
      if (!res.success) refused.push(res.error ?? "refused");
    } catch (e) {
      refused.push(e instanceof Error ? e.message : String(e));
    }
  }
  const sent = ids.length - refused.length;
  if (sent) toast(`${sent} ${sent === 1 ? "file" : "files"} sent to ${strategy.name}${refused.length ? `; ${refused.length} refused: ${refused[0]}` : ""}`, refused.length ? "err" : "ok");
  else toast(`Not sent: ${refused[0] ?? "nothing to read"}`, "err");
  return sent > 0;
}

/** Sends a file the server could not read back to be read again. */
export async function retryFile(path: string): Promise<boolean> {
  try {
    const res = await api.retryStatementFile(path);
    if (!res.success) return say("Not sent back", res.error);
    toast("Sent back to be read again", "ok");
    return true;
  } catch (e) {
    return say("Not sent back", e);
  }
}

/** Opens a statement's file in its own app, or shows it in its folder. */
export async function openFile(path: string, reveal = false): Promise<void> {
  try {
    const res = await (reveal ? api.revealStatementFile(path) : api.openStatementFile(path));
    if (!res.success) say(reveal ? "Not shown" : "Not opened", res.error);
  } catch (e) {
    say(reveal ? "Not shown" : "Not opened", e);
  }
}

/** Puts files where the server's watcher reads them; it stages them by itself. */
export async function addFiles(source: string, files: File[]): Promise<number> {
  const drops = await Promise.all(files.map(async (file) => ({ name: file.name, data: await asBase64(file) })));
  const res = await api.addStatementFiles(source, drops);
  if (!res.success) throw new Error(res.error ?? "the files were not placed");
  localStorage.setItem("maia.statements.lastDropSource", source);
  return res.data?.length ?? 0;
}

/** The source last used, or the one a file's name points to. */
export function guessSource(files: File[]): string {
  const name = files.map((f) => f.name.toLowerCase()).join(" ");
  if (/t212|trading.?212/.test(name)) return "trading212";
  if (/firstrade/.test(name)) return "firstrade";
  if (/agricole|\bca\b|ca_/.test(name)) return "credit_agricole";
  return localStorage.getItem("maia.statements.lastDropSource") ?? "credit_agricole";
}
