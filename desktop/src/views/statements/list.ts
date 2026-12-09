import type { StatementFeedStatus, StatementSummary } from "../../lib/api";
import { escapeHtml, formatEpoch } from "../../lib/dom";
import { STATUS_LABELS, statusBadge, statementTitle, basename } from "./format";

/* The list of statements, grouped by file, and the Trading 212 feed. */

export const AWAITING_STATUSES = new Set(["staged", "partial", "error"]);

/** Groups statements by the file they were staged from.
 *
 *  A CA export contains one account section per account, which the parser
 *  stages as one statement each; grouping them by `source_path` is what makes
 *  "the file" visible in the UI. Statements without a source path (feed
 *  syncs) stand alone under a pseudo-group. */
export function groupStatements(items: StatementSummary[]): { key: string; label: string; statements: StatementSummary[] }[] {
  const groups = new Map<string, StatementSummary[]>();
  for (const s of items) {
    const key = s.sourcePath ?? `~${s.id}`;
    const list = groups.get(key) ?? [];
    list.push(s);
    groups.set(key, list);
  }
  return [...groups.entries()].map(([key, statements]) => ({
    key,
    label: key.startsWith("~") ? statementTitle(statements[0]) : basename(key),
    statements,
  }));
}

function groupPending(statements: StatementSummary[]): number {
  return statements.reduce((sum, s) => sum + s.pendingCount, 0);
}

/** How many entries of a group failed to import and can be retried. */
function groupErrors(statements: StatementSummary[]): number {
  return statements.reduce((sum, s) => sum + s.errorCount, 0);
}

/** How many *accounts* a group covers, not how many statements.
 *
 *  They are the same thing for a dropped file — one statement per account —
 *  but a feed stages one statement per month, and counting those as accounts
 *  is the mistake that made a single export read as 34 of them. */
function groupAccounts(statements: StatementSummary[]): number {
  return new Set(statements.map((s) => s.accountId ?? s.accountNumber ?? s.id)).size;
}

function bulkBar(label: string, actions: { import?: boolean; skip?: boolean; "delete"?: boolean }): string {
  return `
    <div class="sticky bottom-0 z-10 flex flex-wrap items-center gap-2 rounded border border-surface-700 bg-base-200/95 p-2 backdrop-blur">
      <span class="text-sm text-ink-300">${escapeHtml(label)}</span>
      <span class="flex-1"></span>
      ${actions.import ? `<button class="btn btn-primary btn-xs" type="button" data-action="bulk-import">Import selected</button>` : ""}
      ${actions.skip ? `<button class="btn btn-ghost btn-xs" type="button" data-action="bulk-skip">Skip selected</button>` : ""}
      ${actions.delete ? `<button class="btn btn-ghost btn-xs text-err-400" type="button" data-action="bulk-delete">Delete…</button>` : ""}
      <button class="btn btn-ghost btn-xs" type="button" data-action="bulk-clear">Clear</button>
    </div>`;
}

export function listHtml(
  items: StatementSummary[],
  selectedId: string | null,
  selectedStatements: string[],
): string {
  if (items.length === 0) {
    return `<div class="p-4 text-center text-sm text-ink-500">No statements in this view. Use Add statement above to drop CSV exports in, upload from the phone, or sync Trading 212.</div>`;
  }
  const picked = new Set(selectedStatements);
  const groups = groupStatements(items).map(({ key, label, statements }) => {
    const allPicked = statements.every((s) => picked.has(s.id));
    const somePicked = statements.some((s) => picked.has(s.id));
    const rows = statements
      .map((s) => {
        const period = s.periodStart && s.periodEnd ? `${s.periodStart} → ${s.periodEnd}` : "";
        // The checkbox sits outside the row button (an input cannot nest in
        // one), so it is offset by hand: mt-3 matches .list-row's own p-3,
        // which is what puts the row's first line where it is.
        return `
        <div class="flex items-start gap-2">
          <input type="checkbox" class="checkbox checkbox-sm mt-3" data-statement-check="${escapeHtml(s.id)}" ${picked.has(s.id) ? "checked" : ""} title="Select for bulk actions" />
          <button class="list-row w-full text-left ${selectedId === s.id ? "active" : ""}" type="button" data-statement-id="${escapeHtml(s.id)}">
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-2">
                <span class="truncate text-sm font-medium text-ink-100">${escapeHtml(statementTitle(s))}</span>
                <span class="badge ${statusBadge(s.status)}">${escapeHtml(STATUS_LABELS[s.status] ?? s.status)}</span>
              </div>
              <div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-ink-500">
                ${s.accountNumber ? `<span class="font-mono">${escapeHtml(s.accountNumber)}</span>` : ""}
                ${period ? `<span>${escapeHtml(period)}</span>` : ""}
                <span>${s.pendingCount} pending</span>
                ${s.errorCount > 0 ? `<span class="text-err-400">${s.errorCount} failed</span>` : ""}
              </div>
            </div>
          </button>
        </div>`;
      })
      .join("");
    return `
      <div class="rounded-lg border border-base-300 bg-base-100">
        <div class="flex items-center gap-2 px-3 py-2">
          <input type="checkbox" class="checkbox checkbox-sm" data-file-check="${escapeHtml(key)}" ${allPicked ? "checked" : ""} ${somePicked && !allPicked ? "data-indeterminate" : ""} title="Select all accounts of this file" />
          <button class="min-w-0 flex-1 text-left" type="button" data-action="open-file" data-file-path="${escapeHtml(key.startsWith("~") ? "" : key)}">
            <span class="text-sm font-medium text-ink-200 underline decoration-base-300 underline-offset-2">${escapeHtml(label)}</span>
            <span class="ml-2 text-xs text-ink-500">${groupAccounts(statements)} account${groupAccounts(statements) !== 1 ? "s" : ""} · ${groupPending(statements)} entr${groupPending(statements) !== 1 ? "ies" : "y"} pending${groupErrors(statements) > 0 ? ` · ${groupErrors(statements)} failed` : ""}</span>
          </button>
          ${key.startsWith("~") ? "" : `<button class="btn btn-ghost btn-xs" type="button" data-action="open-file" data-file-path="${escapeHtml(key)}">Review file</button>`}
        </div>
        <div class="space-y-0.5 border-t border-base-300 p-1">${rows}</div>
      </div>`;
  });
  return `
    ${picked.size > 0 ? bulkBar(`${picked.size} statement${picked.size !== 1 ? "s" : ""} selected`, { import: true, delete: true }) : ""}
    <div class="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto">${groups.join("")}</div>`;
}

export function feedCard(feeds: StatementFeedStatus[]): string {
  if (feeds.length === 0) return "";
  const t212 = feeds.find((feed) => feed.provider === "trading212");
  if (!t212) return "";
  const state = !t212.enabled
    ? `<span class="badge badge-muted">disabled</span>`
    : !t212.credentialsSet
      ? `<span class="badge badge-warn">credentials missing</span>`
      : t212.status === "error"
        ? `<span class="badge badge-err">error</span>`
        : `<span class="badge badge-ok">${escapeHtml(t212.status)}</span>`;
  return `
    <div class="rounded border border-surface-800 bg-base-100 p-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <span class="text-sm font-medium text-ink-200">Trading 212</span>
          ${state}
          <span class="text-xs text-ink-500">${escapeHtml(t212.environment)} · ${t212.lookbackDays}d lookback</span>
        </div>
        <button class="btn btn-secondary btn-xs" type="button" data-action="sync-feed" ${!t212.enabled || !t212.credentialsSet ? "disabled" : ""}>Sync now</button>
      </div>
      ${t212.lastSyncedAt ? `<div class="mt-1 text-xs text-ink-500">Last sync ${escapeHtml(formatEpoch(t212.lastSyncedAt))}</div>` : ""}
      ${t212.lastError ? `<div class="mt-1 text-xs text-err-400">${escapeHtml(t212.lastError)}</div>` : ""}
    </div>`;
}
