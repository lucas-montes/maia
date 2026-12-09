import type { StatementLine, TransferMatch } from "../../lib/api";
import { escapeHtml, formatEpoch } from "../../lib/dom";
import { localMatchSide, tradeLabel, tradeOf } from "../../lib/statementReview";
import { money, lineStatusBadge } from "./format";

/* The rows both reviews share: entries, transfers, and why there are none. */

/** One entry row. [selectable] comes from `selectableLineIds` rather than from
 *  the line's own status, so the checkbox a row shows and the set select-all
 *  picks can never disagree. */
export function lineRow(line: StatementLine, checked: boolean, selectable: boolean): string {
  const type = line.suggestedType ?? (line.amount < 0 ? "expense" : "income");
  // A trade is booked between the broker's cash and securities accounts; its
  // type and category are not the user's to pick, so it shows what it is.
  const trade = tradeOf(line);
  const label = tradeLabel(trade);
  const typeCell = trade
    ? `<span class="badge">trade</span>`
    : selectable
      ? `<select class="select select-xs select-bordered w-full" data-type-for="${escapeHtml(line.id)}">
            <option value="expense" ${type === "expense" ? "selected" : ""}>expense</option>
            <option value="income" ${type === "income" ? "selected" : ""}>income</option>
            <option value="transfer" ${type === "transfer" ? "selected" : ""}>transfer</option>
          </select>`
      : "";
  const categoryCell = trade
    ? `<span class="text-xs text-ink-500">${trade.side === "buy" ? "cash → securities" : "securities → cash"}</span>`
    : selectable
      ? `<input class="input input-xs input-bordered w-full" placeholder="category" value="${escapeHtml(line.suggestedCategory ?? "")}" data-category-for="${escapeHtml(line.id)}" />`
      : "";
  return `
    <tr data-line-row="${escapeHtml(line.id)}" class="${checked ? "bg-surface-800/40" : ""}">
      <td class="w-8 align-top">
        ${selectable ? `<input type="checkbox" class="checkbox checkbox-sm align-top" data-line-id="${escapeHtml(line.id)}" ${checked ? "checked" : ""} />` : ""}
      </td>
      <td class="whitespace-nowrap align-top text-xs text-ink-400">${escapeHtml(formatEpoch(line.postedAt))}</td>
      <td class="align-top">
        ${label ? `<div class="text-sm text-ink-200">${escapeHtml(label)}</div><div class="text-xs text-ink-500">${escapeHtml(line.description)}</div>` : `<div class="text-sm text-ink-200">${escapeHtml(line.description)}</div>`}
        ${line.importError ? `<div class="mt-1 text-xs text-err-400">${escapeHtml(line.importError)}</div>` : ""}
      </td>
      <td class="whitespace-nowrap text-right align-top font-mono text-sm ${line.amount < 0 ? "text-err-400" : "text-ok-400"}">
        ${escapeHtml(money(line.amount, line.currencyCode))}
      </td>
      <td class="w-32 align-top">${typeCell}</td>
      <td class="w-36 align-top">${categoryCell}</td>
      <td class="whitespace-nowrap align-top">${lineStatusBadge(line)}</td>
    </tr>`;
}

/** Transfers as one row each: money moving between two of your own accounts.
 *
 *  A match may have one side in another statement of the same file (a CA file
 *  stages one statement per account); the row names both accounts, and only a
 *  line present in [localIds] can be selected here. When neither side is yet
 *  tied to a real account, a per-row counterpart picker chooses where the
 *  money goes — or nothing at all, which imports the line as a plain
 *  expense/income instead of an invented account. */
export function transferRowsHtml(
  matches: TransferMatch[],
  localIds: Set<string>,
  selected: Set<string>,
  accounts: { id: string; name: string; type: string }[],
  selectableIds: Set<string>,
): string {
  const live = matches.filter((m) => m.status !== "dismissed");
  if (live.length === 0) return "";
  const rows = live
    .map((match: TransferMatch) => {
      const debit = match.debit;
      const credit = match.credit;
      const localId = localMatchSide(match, localIds);
      const checked = localId !== null && selected.has(localId);
      const selectable = localId !== null && selectableIds.has(localId);
      const confidence = Math.round(match.confidence * 100);
      const badge =
        match.status === "auto"
          ? `<span class="badge badge-ok">auto · ${confidence}%</span>`
          : match.status === "linked"
            ? `<span class="badge badge-ok">linked</span>`
            : `<span class="badge badge-warn">suggested · ${confidence}%</span>`;
      const outAccount = match.debitAccountName ? escapeHtml(match.debitAccountName) : "Out";
      const inAccount = match.creditAccountName ? escapeHtml(match.creditAccountName) : "In";
      return `
        <tr data-transfer-match="${escapeHtml(match.id)}">
          <td class="w-8 align-top">
            ${selectable ? `<input type="checkbox" class="checkbox checkbox-sm align-top" data-line-id="${escapeHtml(localId)}" ${checked ? "checked" : ""} />` : ""}
          </td>
          <td class="whitespace-nowrap align-top text-xs text-ink-400">${escapeHtml(formatEpoch(debit.postedAt))}</td>
          <td class="align-top">
            <div class="text-xs text-ink-500">${outAccount} <span class="text-ink-400">→</span> ${inAccount}</div>
            <div class="text-sm text-ink-200">${escapeHtml(debit.description)}</div>
            ${match.reason ? `<div class="mt-1 text-xs text-ink-500">${escapeHtml(match.reason)}</div>` : ""}
          </td>
          <td class="whitespace-nowrap text-right align-top font-mono text-sm">
            <span class="text-err-400">${escapeHtml(money(debit.amount, debit.currencyCode))}</span>
            <span class="text-ink-500"> → </span>
            <span class="text-ok-400">${escapeHtml(money(credit.amount, credit.currencyCode))}</span>
          </td>
          <td class="align-top">${badge}</td>
          <td class="align-top">
            ${selectable
              ? `<select class="select select-xs select-bordered w-40" data-counterpart-for="${escapeHtml(localId)}" title="Pick where the money moves — or leave empty to book as expense/income">
                  <option value="">— import as expense/income —</option>
                  ${accounts
                    .map(
                      (a) =>
                        `<option value="${escapeHtml(a.id)}">${escapeHtml(a.name)} (${escapeHtml(a.type)})</option>`,
                    )
                    .join("")}
                </select>`
              : `<span class="text-xs text-ink-500">${match.status === "auto" ? "both sides import as one transfer" : "suggested: importing one side leaves the other separate"}</span>`}
          </td>
        </tr>`;
    })
    .join("");
  return `
    <div class="rounded border border-surface-800 bg-base-100 p-4">
      <h3 class="text-sm font-medium text-ink-200">Transfers <span class="font-normal text-ink-500">(money between your own accounts)</span></h3>
      <p class="mt-1 mb-2 text-xs text-ink-500">An automatic pair imports as one transfer; pick the other account when the review does not know it, or leave the choice empty to book the entry as a plain expense or income.</p>
      <table class="table table-sm w-full">
        <thead><tr><th></th><th>Date</th><th>Movement</th><th class="text-right">Amount</th><th>Match</th><th>Counterpart</th></tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}

/** The review's explanation when it holds nothing to import.
 *
 *  An entry that duplicates another file is neither importable nor settled:
 *  the claim is released when the other file is discarded, so re-dropping this
 *  one re-reads it. Without an explanation the review reads as broken -- a
 *  table of entries with no checkboxes and nothing saying why.
 */
export function duplicatesHtml(duplicates: number): string {
  return `
    <div class="rounded border border-surface-800 bg-base-100 p-4">
      <h3 class="text-sm font-medium text-ink-200">Every entry duplicates another file</h3>
      <p class="mt-1 text-xs text-ink-500">${duplicates} entr${duplicates !== 1 ? "ies" : "y"} ${duplicates !== 1 ? "are" : "is"} already staged elsewhere, so there is nothing to import from this file. Re-drop the file to re-read it: the verdicts are recomputed, so an entry whose claim has been released comes back as importable.</p>
    </div>`;
}
