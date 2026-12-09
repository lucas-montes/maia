import type { StatementDetail } from "../../lib/api";
import { escapeHtml, formatEpoch } from "../../lib/dom";
import { extractedBy, isUnbookableTrade, liveMatches, matchedLineIds, parsedRowsSummary, reviewEmptiness, selectableLineIds } from "../../lib/statementReview";
import { STATUS_LABELS, statusBadge, money, statementTitle } from "./format";
import { lineRow, transferRowsHtml, duplicatesHtml } from "./entries";

/* The review of one statement. */

export function detailHtml(
  detail: StatementDetail,
  selected: Set<string>,
  accounts: { id: string; name: string; type: string }[],
): string {
  const s = detail.statement;
  const matched = matchedLineIds(liveMatches([detail]));
  const trades = detail.lines.filter(isUnbookableTrade);
  const ordinary = detail.lines.filter(
    (line) => !isUnbookableTrade(line) && !matched.has(line.id),
  );
  const selectable = selectableLineIds([detail]);
  const pending = detail.lines.filter((line) => line.status === "pending").length;
  const failed = detail.lines.filter((line) => line.status === "error").length;
  const emptiness = reviewEmptiness([detail]);
  const rows = parsedRowsSummary(s.parsed);

  const tradeRows = trades
    .map(
      (line) => `
        <tr>
          <td class="whitespace-nowrap text-xs text-ink-400">${escapeHtml(formatEpoch(line.postedAt))}</td>
          <td class="text-sm text-ink-300">${escapeHtml(line.description)}</td>
          <td class="text-right text-xs text-ink-500">informational</td>
        </tr>`,
    )
    .join("");

  return `
    <div class="min-h-0 flex-1 space-y-4 overflow-auto">
      <div class="rounded border border-surface-800 bg-base-100 p-4">
        <div class="mb-3 flex flex-wrap items-center gap-2">
          <h3 class="text-sm font-medium text-ink-200">${escapeHtml(statementTitle(s))}</h3>
          <span class="badge ${statusBadge(s.status)}">${escapeHtml(STATUS_LABELS[s.status] ?? s.status)}</span>
          ${s.accountNumber ? `<span class="font-mono text-xs text-ink-500">${escapeHtml(s.accountNumber)}</span>` : ""}
        </div>
        <div class="grid grid-cols-2 gap-3 text-sm">
          <div><span class="text-ink-500">Source:</span> <span class="text-ink-300">${escapeHtml(s.source)}</span></div>
          <div><span class="text-ink-500">Currency:</span> <span class="text-ink-300">${escapeHtml(s.currencyCode)}</span></div>
          <div><span class="text-ink-500">Period:</span> <span class="text-ink-300">${escapeHtml(s.periodStart ?? "?")} → ${escapeHtml(s.periodEnd ?? "?")}</span></div>
          <div><span class="text-ink-500">Account:</span> <span class="text-ink-300">${escapeHtml(s.resolvedAccountName ?? `will be created on import (${s.accountName})`)}</span></div>
          <div><span class="text-ink-500">Opening:</span> <span class="font-mono text-ink-300">${s.openingBalance === null ? "?" : escapeHtml(money(s.openingBalance, s.currencyCode))}</span></div>
          <div><span class="text-ink-500">Closing:</span> <span class="font-mono text-ink-300">${s.closingBalance === null ? "?" : escapeHtml(money(s.closingBalance, s.currencyCode))}</span></div>
          <div><span class="text-ink-500">Entries:</span> <span class="text-ink-300">${detail.lines.length} (${pending} pending${failed > 0 ? ` · ${failed} failed` : ""})</span></div>
          ${rows ? `<div><span class="text-ink-500">Rows:</span> <span class="text-ink-300">${escapeHtml(rows)}</span></div>` : ""}
          ${extractedBy(s.parsed) ? `<div><span class="text-ink-500">Read by:</span> <span class="font-mono text-ink-300">${escapeHtml(extractedBy(s.parsed))}</span></div>` : ""}
          <div><span class="text-ink-500">Updated:</span> <span class="text-ink-300">${escapeHtml(formatEpoch(s.updatedAt))}</span></div>
        </div>
        ${s.parseError ? `<div class="mt-3 rounded border border-surface-800 bg-base-100 p-2 text-xs text-err-400">Parse failed: ${escapeHtml(s.parseError)}</div>` : ""}
        ${s.warnings.length > 0 ? `<div class="mt-3 rounded border border-surface-800 bg-base-100 p-2 text-xs text-warn-400">${s.warnings.map((w) => escapeHtml(w)).join("<br />")}</div>` : ""}
      </div>

      ${transferRowsHtml(detail.matches, new Set(detail.lines.map((line) => line.id)), selected, accounts, selectable)}

      ${trades.length > 0 ? `<div class="rounded border border-surface-800 bg-base-100 p-4">
        <h3 class="mb-2 text-sm font-medium text-ink-200">Trades <span class="font-normal text-ink-500">(nothing to book: read before trades kept their details, or no cash moved)</span></h3>
        <table class="table table-xs w-full">
          <thead><tr><th>Date</th><th>Description</th><th class="text-right">Status</th></tr></thead>
          <tbody>${tradeRows}</tbody>
        </table>
      </div>` : ""}

      ${emptiness.importable === 0 && emptiness.duplicates > 0 ? duplicatesHtml(emptiness.duplicates) : ""}

      <div class="rounded border border-surface-800 bg-base-100 p-4">
        <div class="mb-2 flex items-center justify-between">
          <h3 class="text-sm font-medium text-ink-200">Entries to add</h3>
          <div class="flex items-center gap-2">
            <button class="btn btn-ghost btn-xs" type="button" data-action="select-all" ${selectable.size === 0 ? "disabled" : ""}>Select all</button>
            <button class="btn btn-ghost btn-xs" type="button" data-action="select-none" ${selected.size === 0 ? "disabled" : ""}>Clear</button>
          </div>
        </div>
        <table class="table table-sm w-full">
          <thead>
            <tr>
              <th></th><th>Date</th><th>Description</th><th class="text-right">Amount</th>
              <th>Type</th><th>Category</th><th>Status</th>
            </tr>
          </thead>
          <tbody>
            ${ordinary.map((line) => lineRow(line, selected.has(line.id), selectable.has(line.id))).join("") || `<tr><td colspan="7" class="text-center text-sm text-ink-500">No importable lines.</td></tr>`}
          </tbody>
        </table>
      </div>

      <div class="flex flex-wrap items-center gap-3">
        <button class="btn btn-ghost btn-sm" type="button" data-action="statements-back">← Back to list</button>
        <button class="btn btn-primary btn-sm" type="button" data-action="import-selected" ${selected.size === 0 ? "disabled" : ""}>Import selected (${selected.size})</button>
        <button class="btn btn-secondary btn-sm" type="button" data-action="import-all" ${pending === 0 ? "disabled" : ""}>Import all pending</button>
        <button class="btn btn-ghost btn-sm" type="button" data-action="skip-selected" ${selected.size === 0 ? "disabled" : ""}>Skip selected</button>
        <button class="btn btn-ghost btn-sm" type="button" data-action="ignore-statement" ${s.status === "imported" ? "disabled" : ""}>Ignore statement</button>
        <button class="btn btn-ghost btn-sm text-err-400" type="button" data-action="delete-statement">Delete</button>
      </div>
    </div>`;
}
