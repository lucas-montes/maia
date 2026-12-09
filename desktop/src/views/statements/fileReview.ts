import type { FinanceAccountRoot, ImportPreview, PreviewAccount, StatementDetail, StatementLine, TransferMatch } from "../../lib/api";
import { escapeHtml, formatEpoch } from "../../lib/dom";
import { isImportable, isUnbookableTrade, liveMatches, matchedLineIds, parsedRowsSummary, reviewEmptiness, selectableLineIds } from "../../lib/statementReview";
import { money, statementTitle, basename, monthOf } from "./format";
import { lineRow, transferRowsHtml, duplicatesHtml } from "./entries";

/* The review of a whole file: what the import will do, its accounts and entries. */

/** The headline: what this import will do, in the import's own words.
 *
 *  Every number here comes from `POST /statements/preview`, which is the real
 *  import run in a rolled-back transaction — so the summary on screen is the
 *  summary the button produces. The page used to render its own reading of the
 *  statement rows instead, which is how it came to promise 34 accounts for a
 *  file that would create one. */
function summaryHtml(
  preview: ImportPreview | null,
  previewing: boolean,
  selected: number,
  selectable: number,
): string {
  if (selected === 0) {
    if (selectable === 0) {
      // Nothing to tick, so do not tell the user to tick something.
      return `
      <div class="rounded border border-surface-800 bg-base-100 p-4 text-sm text-ink-500">
        There is nothing to import here.
      </div>`;
    }
    return `
      <div class="rounded border border-surface-800 bg-base-100 p-4 text-sm text-ink-500">
        Nothing selected. Tick the entries to import — the summary here is the import's own answer,
        not an estimate of it.
      </div>`;
  }
  if (!preview) {
    return `
      <div class="rounded border border-surface-800 bg-base-100 p-4 text-sm text-ink-500">
        Working out what this import would do…
      </div>`;
  }
  const t = preview.totals;
  const part = (count: number, text: string, cls = "text-ink-200") =>
    count > 0 ? `<span class="${cls}">${count} ${text}</span>` : "";
  const parts = [
    part(t.files, `file${t.files !== 1 ? "s" : ""}`, "text-ink-400"),
    part(t.accountsToCreate, `account${t.accountsToCreate !== 1 ? "s" : ""} to create`, "text-warn-400"),
    part(t.accountsReused, `existing account${t.accountsReused !== 1 ? "s" : ""}`, "text-ink-400"),
    part(t.transactions, `transaction${t.transactions !== 1 ? "s" : ""}`),
    part(t.transferPairs, `transfer pair${t.transferPairs !== 1 ? "s" : ""} merged`),
    part(t.duplicates, "duplicates suppressed", "text-warn-400"),
    part(t.informational, "informational", "text-ink-500"),
    part(t.errors, `error${t.errors !== 1 ? "s" : ""}`, "text-err-400"),
  ].filter(Boolean);
  return `
    <div class="rounded border ${t.errors > 0 ? "border-err-700" : "border-surface-800"} bg-base-100 p-4">
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="text-sm font-medium text-ink-200">Importing will</h3>
        ${previewing ? `<span class="badge badge-muted">updating…</span>` : ""}
      </div>
      <div class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        ${parts.join(`<span class="text-ink-600">·</span>`) || `<span class="text-ink-500">do nothing</span>`}
      </div>
    </div>`;
}

/** Per-line failures, before the click rather than after it. */
function previewErrorsHtml(preview: ImportPreview | null): string {
  if (!preview || preview.errors.length === 0) return "";
  const rows = preview.errors
    .map(
      (error) => `
        <tr>
          <td class="whitespace-nowrap align-top text-xs text-ink-400">${escapeHtml(formatEpoch(error.postedAt))}</td>
          <td class="align-top text-sm text-ink-200">${escapeHtml(error.description)}</td>
          <td class="whitespace-nowrap text-right align-top font-mono text-sm text-ink-300">${escapeHtml(money(error.amount, error.currencyCode))}</td>
          <td class="align-top text-xs text-err-400">${escapeHtml(error.error)}</td>
        </tr>`,
    )
    .join("");
  return `
    <div class="rounded border border-err-700 bg-base-100 p-4">
      <h3 class="text-sm font-medium text-err-400">These entries cannot be imported yet</h3>
      <p class="mt-1 mb-2 text-xs text-ink-500">Reported by the import itself, so the problem is visible before the button rather than after it. A missing exchange rate is the common one — add it under FX rates and re-check.</p>
      <table class="table table-sm w-full">
        <thead><tr><th>Date</th><th>Description</th><th class="text-right">Amount</th><th>Why</th></tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}

/** Merges, shown as merges: one row per collapse, with what it collapsed. */
function mergesHtml(preview: ImportPreview | null): string {
  if (!preview) return "";
  const transfers = preview.transfers
    .map(
      (transfer) => `
        <tr>
          <td class="whitespace-nowrap align-top text-xs text-ink-400">${escapeHtml(formatEpoch(transfer.postedAt))}</td>
          <td class="align-top text-sm">
            <span class="text-ink-200">${escapeHtml(transfer.fromAccount)}</span>
            <span class="text-ink-500"> → </span>
            <span class="text-ink-200">${escapeHtml(transfer.toAccount)}</span>
            <div class="text-xs text-ink-500">${escapeHtml(transfer.description)}</div>
          </td>
          <td class="whitespace-nowrap text-right align-top font-mono text-sm text-ink-300">${escapeHtml(money(transfer.amount, transfer.currencyCode))}</td>
          <td class="align-top text-xs text-ink-500">two entries, one transfer</td>
        </tr>`,
    )
    .join("");
  const duplicates = preview.duplicates
    .map(
      (duplicate) => `
        <tr>
          <td class="whitespace-nowrap align-top text-xs text-ink-400">${escapeHtml(formatEpoch(duplicate.postedAt))}</td>
          <td class="align-top text-sm text-ink-200">${escapeHtml(duplicate.description)}</td>
          <td class="whitespace-nowrap text-right align-top font-mono text-sm text-ink-300">${escapeHtml(money(duplicate.amount, duplicate.currencyCode))}</td>
          <td class="align-top text-xs text-ink-500">${duplicate.keptFrom ? `already imported from ${escapeHtml(basename(duplicate.keptFrom))}` : "already staged elsewhere"}</td>
        </tr>`,
    )
    .join("");
  if (!transfers && !duplicates) return "";
  return `
    <div class="rounded border border-surface-800 bg-base-100 p-4">
      <h3 class="text-sm font-medium text-ink-200">Entries that merge</h3>
      <p class="mt-1 mb-2 text-xs text-ink-500">Shown as one row each, so a collapse is explained rather than leaving two entries to reconcile by eye.</p>
      <table class="table table-sm w-full">
        <thead><tr><th>Date</th><th>What</th><th class="text-right">Amount</th><th>Becomes</th></tr></thead>
        <tbody>${transfers}${duplicates}</tbody>
      </table>
    </div>`;
}

/** The target accounts, grouped by identity and stated once each.
 *
 *  A group is an account, not a statement: two files of the same Firstrade
 *  export are one row listing both files, rather than one proposal each. */
function accountGroupsHtml(
  preview: ImportPreview | null,
  previewing: boolean,
  statements: StatementDetail[],
  selected: Set<string>,
  selectable: Set<string>,
  overrides: Record<string, string>,
  roots: FinanceAccountRoot[],
): string {
  // The panel is built from the *file's* accounts, not from the preview's.
  //
  // The preview only describes statements with something selected, so driving
  // the panel off it made an account's whole row — checkbox, "Institution"
  // picker, adopt-identity buttons — disappear the moment its entries were
  // unticked, which is exactly when the user is most likely to want them. The
  // rows are stable; the preview fills in what the import would do with each.
  const groups = new Map<string, StatementDetail[]>();
  for (const detail of statements) {
    const s = detail.statement;
    const key = `${s.source}:${s.accountNumber ?? s.id}`;
    groups.set(key, [...(groups.get(key) ?? []), detail]);
  }
  if (groups.size === 0) {
    return `<div class="rounded border border-surface-800 bg-base-100 p-4 text-sm text-ink-500">No accounts in this file.</div>`;
  }
  const rows = [...groups.values()]
    .map((details) => {
      const ids = new Set(details.map((detail) => detail.statement.id));
      const first = details[0].statement;
      const described = preview?.accounts.find((candidate) =>
        candidate.statementIds.some((id) => ids.has(id)),
      );
      // The institution of the statement's own source, if it exists yet.
      const sourceRoot = roots.find((root) => root.source === first.source);
      // Nothing selected from this account: say so rather than guessing what
      // an import that excludes it would have done with it.
      const account: PreviewAccount = described ?? {
        accountId: null,
        name: first.resolvedAccountName ?? first.accountName,
        accountType: "",
        source: first.source,
        externalId: first.accountNumber,
        institution: sourceRoot?.name ?? first.institution,
        institutionIsNew: !sourceRoot,
        resolution: "untouched",
        statementIds: [...ids],
        files: details
          .map((detail) => detail.statement.sourcePath)
          .filter((path): path is string => Boolean(path)),
        transactions: 0,
        suggestions: [],
      };
      const lines = details.flatMap((detail) => detail.lines.filter((line) => selectable.has(line.id)));
      const allPicked = lines.length > 0 && lines.every((line) => selected.has(line.id));
      const somePicked = lines.some((line) => selected.has(line.id));
      const under = ` <span class="text-ink-500">under</span> <span class="text-ink-200">${escapeHtml(account.institution)}</span>${account.institutionIsNew ? ` <span class="badge badge-warn">new institution</span>` : ""}`;
      const resolution =
        account.resolution === "existing"
          ? `<span class="text-ink-400">uses existing account</span> <span class="text-ink-200">${escapeHtml(account.name)}</span>${under}`
          : account.resolution === "willCreate"
            ? `<span class="badge badge-warn">will be created</span> <span class="text-ink-200">${escapeHtml(account.name)}</span> <span class="text-ink-500">(${escapeHtml(account.accountType)})</span>${under}`
              : `<span class="text-ink-200">${escapeHtml(account.name)}</span> <span class="text-ink-500">— nothing selected${previewing ? ", checking…" : ""}</span>`;
      const override = details
        .map((detail) => overrides[detail.statement.id])
        .find((value) => value !== undefined);
      // The user picks the institution, never the account: the server decides
      // which of its accounts each entry lands in. Offered: the statement's own
      // institution (the default) and the ones made by hand, with no source yet,
      // which the import adopts. Another institution's root is never offered —
      // the server would refuse it.
      const options = roots
        .filter((root) => root.source === null)
        .map(
          (candidate) =>
            `<option value="${escapeHtml(candidate.id)}" ${candidate.id === override ? "selected" : ""}>${escapeHtml(candidate.name)} (${escapeHtml(candidate.kind)})</option>`,
        )
        .join("");
      const defaultInstitution = sourceRoot?.name ?? first.institution;
      // Accepting a suggestion writes the number onto the chosen account, so a
      // guess becomes an exact match from then on and never has to be trusted
      // twice.
      const suggestions =
        account.resolution === "willCreate" && account.externalId
          ? account.suggestions
              .map(
                (suggestion) => `
                  <button class="btn btn-ghost btn-xs" type="button"
                    data-action="adopt-identity"
                    data-account-id="${escapeHtml(suggestion.id)}"
                    data-source="${escapeHtml(account.source)}"
                    data-external-id="${escapeHtml(account.externalId ?? "")}"
                    title="${escapeHtml(suggestion.reason)}">
                    It is ${escapeHtml(suggestion.name)}
                  </button>`,
              )
              .join("")
          : "";
      return `
        <div class="rounded border border-surface-800 bg-base-200/40 p-3" data-account-group>
          <div class="flex flex-wrap items-start gap-2">
            <input type="checkbox" class="checkbox checkbox-sm mt-0.5" data-group-check="${escapeHtml(details.map((d) => d.statement.id).join(","))}"
              ${allPicked ? "checked" : ""} ${somePicked && !allPicked ? "data-indeterminate" : ""}
              ${lines.length === 0 ? "disabled" : ""} title="Select every entry of this account" />
            <div class="min-w-0 flex-1">
              <div class="text-sm">${resolution}</div>
              <div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-ink-500">
                ${account.externalId ? `<span class="font-mono">${escapeHtml(account.externalId)}</span>` : ""}
                <span>${account.transactions} entr${account.transactions !== 1 ? "ies" : "y"} to import</span>
                <span>from ${account.files.map((file) => escapeHtml(basename(file))).join(", ")}</span>
              </div>
              ${suggestions ? `<div class="mt-2 flex flex-wrap items-center gap-2"><span class="text-xs text-ink-500">Already have it?</span>${suggestions}</div>` : ""}
            </div>
            <label class="flex items-center gap-2 text-xs text-ink-500">
              Institution
              <select class="select select-xs select-bordered w-48" data-root-choice="${escapeHtml(details.map((d) => d.statement.id).join(","))}">
                <option value="">${escapeHtml(defaultInstitution)}${sourceRoot ? "" : " (new)"}</option>
                ${options}
              </select>
            </label>
          </div>
        </div>`;
    })
    .join("");
  return `
    <div class="rounded border border-surface-800 bg-base-100 p-4">
      <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
        <h3 class="text-sm font-medium text-ink-200">Accounts</h3>
        <span class="text-xs text-ink-500">grouped by account number, across every file</span>
      </div>
      <div class="space-y-2">${rows}</div>
    </div>`;
}

/** The file review page: every account and entry one dropped file produced.
 *
 *  It leads with what the import will do — the preview, which is the import
 *  itself — and the per-account and per-entry detail sits underneath.
 *  Selection is shared across all accounts, so one import call covers the
 *  whole file. */
export function fileHtml(
  statements: StatementDetail[],
  selected: Set<string>,
  accounts: { id: string; name: string; type: string }[],
  preview: ImportPreview | null,
  previewing: boolean,
  overrides: Record<string, string>,
  roots: FinanceAccountRoot[],
): string {
  const localIds = new Set<string>();
  const trades: StatementLine[] = [];
  for (const detail of statements) {
    for (const line of detail.lines) localIds.add(line.id);
    trades.push(...detail.lines.filter(isUnbookableTrade));
  }
  const matches: TransferMatch[] = liveMatches(statements);
  const selectable = selectableLineIds(statements);

  const pending = statements.reduce(
    (sum, detail) => sum + detail.lines.filter((line) => line.status === "pending").length,
    0,
  );
  const failed = statements.reduce(
    (sum, detail) => sum + detail.lines.filter((line) => line.status === "error").length,
    0,
  );
  const emptiness = reviewEmptiness(statements);

  const matched = matchedLineIds(matches);
  const entrySections = statements
    .map((detail) => {
      const s = detail.statement;
      const ordinary = detail.lines.filter(
        (line) => !isUnbookableTrade(line) && !matched.has(line.id),
      );
      if (ordinary.length === 0) return "";
      // What this account can still add: entries waiting to be reviewed, and
      // entries whose import failed and can be retried.
      const accountPending = ordinary.filter((line) => isImportable(line)).length;
      // What the parser read, kept and dropped, when it kept a record of it.
      const rows = parsedRowsSummary(s.parsed);
      // Month subheadings when the account spans months. A file used to be
      // split into one statement per month, which the review read as one
      // account each; the months were real information, so they are kept —
      // as presentation, which is where they belonged.
      const byMonth = new Map<string, StatementLine[]>();
      for (const line of ordinary) {
        const month = monthOf(line.postedAt);
        byMonth.set(month, [...(byMonth.get(month) ?? []), line]);
      }
      const months = [...byMonth.keys()].sort();
      const body = months
        .map((month) => {
          const rows = (byMonth.get(month) ?? [])
            .map((line) => lineRow(line, selected.has(line.id), selectable.has(line.id)))
            .join("");
          const heading =
            months.length > 1
              ? `<tr><td colspan="7" class="bg-surface-800/30 text-xs font-medium text-ink-400">${escapeHtml(month)}</td></tr>`
              : "";
          return heading + rows;
        })
        .join("");
      return `
        <div class="rounded border border-surface-800 bg-base-100 p-4">
          <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
            <h3 class="text-sm font-medium text-ink-200">${escapeHtml(statementTitle(s))} <span class="font-normal text-ink-500">· ${accountPending} entr${accountPending !== 1 ? "ies" : "y"} to add${rows ? ` · ${escapeHtml(rows)}` : ""}</span></h3>
            ${s.periodStart && s.periodEnd ? `<span class="text-xs text-ink-500">${escapeHtml(s.periodStart)} → ${escapeHtml(s.periodEnd)}</span>` : ""}
          </div>
          <table class="table table-sm w-full">
            <thead>
              <tr>
                <th></th><th>Date</th><th>Description</th><th class="text-right">Amount</th>
                <th>Type</th><th>Category</th><th>Status</th>
              </tr>
            </thead>
            <tbody>${body}</tbody>
          </table>
        </div>`;
    })
    .join("");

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
      ${summaryHtml(preview, previewing, selected.size, emptiness.importable)}

      <div class="flex flex-wrap items-center gap-2">
        <span class="text-xs text-ink-500">${pending} entr${pending !== 1 ? "ies" : "y"} pending in this file${failed > 0 ? ` · ${failed} failed` : ""}</span>
        <span class="flex-1"></span>
        <button class="btn btn-ghost btn-xs" type="button" data-action="select-all" ${selectable.size === 0 ? "disabled" : ""}>Select all</button>
        <button class="btn btn-ghost btn-xs" type="button" data-action="select-none" ${selected.size === 0 ? "disabled" : ""}>Clear</button>
      </div>

      ${accountGroupsHtml(preview, previewing, statements, selected, selectable, overrides, roots)}

      ${previewErrorsHtml(preview)}

      ${mergesHtml(preview)}

      ${emptiness.importable === 0 && emptiness.duplicates > 0 ? duplicatesHtml(emptiness.duplicates) : ""}

      ${entrySections || `<div class="rounded border border-surface-800 bg-base-100 p-4 text-sm text-ink-500">No importable entries in this file.</div>`}

      ${transferRowsHtml(matches, localIds, selected, accounts, selectable)}

      ${trades.length > 0 ? `<div class="rounded border border-surface-800 bg-base-100 p-4">
        <h3 class="mb-2 text-sm font-medium text-ink-200">Trades <span class="font-normal text-ink-500">(nothing to book: read before trades kept their details, or no cash moved)</span></h3>
        <table class="table table-xs w-full">
          <thead><tr><th>Date</th><th>Description</th><th class="text-right">Status</th></tr></thead>
          <tbody>${tradeRows}</tbody>
        </table>
      </div>` : ""}

      <div class="sticky bottom-0 flex flex-wrap items-center gap-3 border-t border-surface-800 bg-base-200/95 py-2 backdrop-blur">
        <button class="btn btn-ghost btn-sm" type="button" data-action="file-back">← Back to list</button>
        <button class="btn btn-primary btn-sm" type="button" data-action="file-import" ${selected.size === 0 ? "disabled" : ""}>
          ${preview ? `Import ${preview.totals.transactions} transaction${preview.totals.transactions !== 1 ? "s" : ""}` : `Import selected (${selected.size})`}
        </button>
        <button class="btn btn-ghost btn-sm" type="button" data-action="file-skip" ${selected.size === 0 ? "disabled" : ""}>Skip selected</button>
        ${preview && preview.totals.errors > 0 ? `<span class="text-xs text-err-400">${preview.totals.errors} entr${preview.totals.errors !== 1 ? "ies" : "y"} will fail — see above</span>` : ""}
      </div>
    </div>`;
}
