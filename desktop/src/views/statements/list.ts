import { goTo } from "../../lib/address";
import type { StatementFeedStatus } from "../../lib/api";
import { escapeHtml, formatEpoch } from "../../lib/dom";
import { FILE_STEPS, type FileRow } from "../../lib/statementSteps";
import { listState } from "../../ui/listState";
import { notice, problem, type ButtonSpec } from "../../ui/parts";
import { askFields } from "../../ui/picker";
import { mountQueuePage } from "../../ui/queuePage";
import { progressHead, progressHtml, reached } from "../../ui/review";
import { addFiles, guessSource, importAll, loadFeed, loadFiles, readFeed, scanFolders, SOURCES } from "./data";

/** The server reads new files by itself; this is how often the list looks. */
const EVERY_MS = 15_000;
const READING_MS = 3_000;

const sourceName = (source: string): string => SOURCES.find(([s]) => s === source)?.[1] ?? source;

function nextStep(row: FileRow): ButtonSpec | null {
  if (row.action === "import") return { label: "Import", kind: "main", action: "import" };
  if (row.action === "check") return { label: "Check", action: "check" };
  return row.action === "open" ? { label: "Open", action: "check" } : null;
}

function feedLine(feed: StatementFeedStatus | null): string {
  if (!feed?.enabled) return "";
  if (!feed.credentialsSet) return notice("<span>Trading 212 is on, but its key is missing. Add it in Settings.</span>");
  if (feed.lastError) return problem(`Trading 212 could not be read: ${feed.lastError}`);
  return "";
}

/** Every dropped file and how far it got. Files are added from here too. */
export function mountStatementList(root: HTMLElement): () => void {
  const state = listState<FileRow>("statements");
  const picker = Object.assign(document.createElement("input"), { type: "file", accept: ".csv,.txt,.pdf", multiple: true, hidden: true });
  let feed: StatementFeedStatus | null = null;
  const source = state.filters.source ?? "";

  const list = mountQueuePage<FileRow>(root, {
    view: "statements",
    title: "Statements",
    many: "statements",
    id: (row) => row.key,
    text: (row) => [row.name, row.institution, sourceName(row.source), row.period, ...row.statements.map((s) => `${s.accountName} ${s.accountNumber ?? ""}`)].join(" "),
    columns: [
      { title: "File", sort: (row) => row.name, cell: (row) => `${escapeHtml(row.name)}<br><small class="rv-quiet">${escapeHtml(sourceName(row.source))}${row.statements.length > 1 ? `, ${row.statements.length} accounts` : ""}</small>` },
      { title: "Period", cell: (row) => escapeHtml(row.period), sort: (row) => row.statements.map((s) => s.periodStart ?? "").sort()[0], className: "rv-date ui-hide-narrow" },
      { title: "Entries", cell: (row) => row.entries.toLocaleString(), sort: (row) => row.entries, className: "ui-number" },
      { title: progressHead(FILE_STEPS), className: "rv-steps-cell", cell: (row) => progressHtml(FILE_STEPS, row.steps), sort: (row) => reached(row.steps) },
      { title: "Now", cell: (row) => `<span class="${row.nowState ? `ui-state-${row.nowState}` : "rv-quiet"}">${escapeHtml(row.now)}</span>` },
    ],
    stages: [
      { key: "reading", label: "Being read", state: "busy", match: (row) => row.stage === "reading" },
      { key: "you", label: "Needs you", state: "waiting", match: (row) => row.stage === "you" || row.stage === "failed" },
      { key: "imported", label: "Imported", state: "done", match: (row) => row.stage === "imported" },
      { key: "ignored", label: "Ignored", match: (row) => row.stage === "ignored" },
    ],
    status: { names: FILE_STEPS, of: (row) => row.steps },
    next: nextStep,
    // A file still being read has no page until its statements are staged.
    opens: (row) => row.statements.length > 0,
    actions: [
      { label: "Read Trading 212 now", action: "feed" },
      { label: "Look for new files", action: "scan" },
      { label: "Add files", kind: "main", action: "add" },
    ],
    extra: `<select class="ui-field" data-choice="source" aria-label="Source" style="width: auto"><option value="">Every source</option>${SOURCES.map(([v, words]) => `<option value="${v}"${v === source ? " selected" : ""}>${words}</option>`).join("")}</select>`,
    onAction: async (action, row, pressed) => {
      if (action === "add") {
        picker.value = "";
        picker.click();
        return;
      }
      if (row && action === "check") return goTo("statements", row.key);
      pressed.disabled = true;
      const done = await (action === "feed" ? readFeed() : action === "scan" ? scanFolders() : row && action === "import" ? importAll(row.key) : Promise.resolve(false));
      pressed.disabled = false;
      if (done) await list.reload();
      if (action === "feed") void showFeed();
    },
    load: loadFiles,
    // Look more often while a file is being read, so it turns up once staged.
    every: (rows) => (rows.some((row) => row.stage === "reading") ? READING_MS : EVERY_MS),
    banner: () => feedLine(feed),
    empty: { title: "No statements yet", how: "Add the files your bank exports, or read Trading 212." },
  });
  list.element.append(picker);

  const showFeed = async (): Promise<void> => {
    feed = await loadFeed();
    const button = list.element.querySelector<HTMLButtonElement>("[data-action='feed']");
    if (button) {
      button.hidden = !feed?.enabled;
      button.title = feed?.lastSyncedAt ? `Last read ${formatEpoch(feed.lastSyncedAt)}` : "";
    }
    list.redraw();
  };
  void showFeed();

  list.element.querySelector("[data-choice='source']")?.addEventListener("change", (event) => {
    state.filters.source = (event.target as HTMLSelectElement).value;
    void list.reload();
  });

  picker.addEventListener("change", () => {
    const files = [...(picker.files ?? [])];
    if (!files.length) return;
    void askFields(
      files.length === 1 ? `Add ${files[0].name}` : `Add ${files.length} files`,
      "The server reads them by itself, and they show up here.",
      [{ name: "source", label: "Exported from", type: "select", value: guessSource(files), options: SOURCES, required: true }],
      "Add",
      async (v) => {
        const placed = await addFiles(String(v.source), files);
        window.setTimeout(() => void list.reload(), 1500);
        return placed;
      },
    );
  });

  return () => list.dispose();
}
