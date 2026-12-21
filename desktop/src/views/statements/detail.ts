import "../../styles/statements.css";
import { formatAddress, goTo } from "../../lib/address";
import { api, type FinanceAccountRoot, type ImportPreview, type PreviewAccount, type StatementDetail, type StatementImportBatchEntry, type StatementImportLine, type StatementLine, type StatementReadings, type TransferMatch } from "../../lib/api";
import { el, escapeHtml } from "../../lib/dom";
import { guardForm, mayLeave } from "../../lib/leave";
import { confirmDialog, toast } from "../../lib/overlay";
import { readingNote } from "../../lib/receiptPage";
import { cash, cell, columnsOf, compare, describe as rowWords, merged, wholeColumn, type Column, type Comparison, type Row } from "../../lib/statementCompare";
import { ACTIONS, cashCheck, cashWhy, draftOf, ENTRY_FIELDS, linkLines, movedBy, noAmount, outsidePeriod, rowOf, withRow, type CashCheck, type EntryDraft } from "../../lib/statementPage";
import { extractedBy, isUnbookableTrade, parsedRowsSummary, liveMatches, localMatchSide, matchedLineIds, reviewEmptiness, selectableLineIds, tradeLabel, tradeOf } from "../../lib/statementReview";
import { accountGroups, basename, periodOf } from "../../lib/statementSteps";
import { listState } from "../../ui/listState";
import { button, emptyList, errorText, notice, path, problem, type ButtonSpec } from "../../ui/parts";
import { pickOne } from "../../ui/picker";
import { afterThis, jsonHtml, placeIn } from "../../ui/review";
import { CASH_OFF } from "../../lib/statementSteps";
import { loadAccounts, loadFile, loadFiles, openFile, pickStatementStrategy, readStatementsWith, waitingKeys, type Account } from "./data";

const PREVIEW_MS = 250;
const READING_MS = 3000;

interface Edit {
  type?: string;
  category?: string;
  counterpart?: string;
}

/** The final beside one model's reading, a row taken across with ←. */
interface CompareState {
  final: Column;
  readings: Column[];
  /** Which of `readings` is beside the final; -1 when there is none. */
  chosen: number;
  cmp: Comparison;
  showSame: boolean;
}

/** What the right side shows: the file, an entry opened where it stands
 *  (`at` null for a new one), the final as JSON text, or the comparison. */
type Pane = { kind: "file" } | { kind: "entry"; at: number | null; lineId: string | null; draft: EntryDraft; before: string } | { kind: "json"; text: string; before: string } | { kind: "compare"; s: CompareState };

function money(amount: number, currency: string): string {
  const n = Math.abs(amount).toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return `${amount < 0 ? "−" : ""}${n} ${currency}`;
}

const day = (ms: number): string => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short" });
const month = (ms: number): string => new Date(ms).toLocaleDateString(undefined, { month: "long", year: "numeric" });
const when = (ms: number): string => new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

/** One dropped file, the way a receipt's page is: the file and its final JSON on
 *  the left; its account, period, cash, entries and details on the right. The
 *  server decides; the import numbers are its own (`POST /statements/preview`). */
export function mountStatementDetail(root: HTMLElement, key: string): () => void {
  let details: StatementDetail[] | null = null;
  let preview: ImportPreview | null = null;
  let previewing = false;
  let selected = new Set<string>();
  const edits: Record<string, Edit> = {};
  let rootChoices: Record<string, string> = {};
  let accounts: Account[] = [];
  let roots: FinanceAccountRoot[] = [];
  let busy = "";
  let failure = "";
  let closed = false;
  let pane: Pane = { kind: "file" };
  let release: (() => void) | null = null;
  /** Going through the entries read without an amount, one after another. */
  let settling = false;
  /** The PDF's readings and final, for a file read by a model. */
  let pdf: { statementId: string; data: StatementReadings } | null = null;
  let readingsTimer = 0;

  const view = el(`
    <div class="rv-page st-page">
      <header data-slot="head"></header>
      <div class="rv-notes" data-slot="notes" aria-live="polite"></div>
      <div class="rv-body">
        <aside class="rv-source" aria-label="The file as it came">
          <div class="st-file" data-slot="file"></div>
          <div class="rv-final"><div class="rv-final-head" data-slot="json-head"></div><pre class="rv-json" data-slot="json"></pre></div>
        </aside>
        <div class="rv-doc" data-slot="doc"></div>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;

  const live = (): StatementDetail[] => (details ?? []).filter((d) => d.statement.status !== "ignored");
  const selectable = (): Set<string> => selectableLineIds(live());
  const ticked = (): string[] => [...selected].filter((id) => selectable().has(id));

  /** The statement read from a PDF, the only kind with readings. */
  const pdfStatement = (): StatementDetail | null => live().find((d) => (d.statement.parsed as { format?: string } | null)?.format === "pdf") ?? null;
  const finalRows = (): Row[] => (pdf?.data.final?.transactions ?? []) as Row[];
  const reading = (): boolean => !!pdf?.data.reading;
  /** Whether the final can be changed now. */
  const canFix = (): boolean => !!pdf?.data.final && !reading() && !busy;
  /** Which final row each staged line came from. */
  const links = (): Map<string, number> => (pdf ? linkLines(pdfStatement()?.lines ?? [], finalRows()) : new Map());
  const done = (l: StatementLine): boolean => l.status === "imported" || l.status === "skipped";
  /** PDF entries read without an amount, still to settle. */
  const openEntries = (): { line: StatementLine; at: number }[] => {
    const rows = finalRows();
    const linked = links();
    return (pdfStatement()?.lines ?? []).flatMap((line) => {
      const at = linked.get(line.id);
      return at !== undefined && !done(line) && noAmount(rows[at]) ? [{ line, at }] : [];
    });
  };

  // ---- Drawing ----

  const render = (): void => {
    if (!details) return;
    const focus = focusMark();
    slot("head").innerHTML = head();
    renderNotes();
    renderFile();
    const doc = slot("doc");
    const top = doc.scrollTop;
    doc.innerHTML = pane.kind === "compare" ? compareHtml(pane.s) : pane.kind === "json" ? jsonEditHtml(pane.text) : pageHtml();
    doc.scrollTop = top;
    doc.querySelectorAll<HTMLInputElement>("[data-some]").forEach((box) => (box.indeterminate = true));
    restore(focus);
  };

  const renderNotes = (): void => {
    // The Cash block speaks for the server's cash warning.
    const warnings = (details ?? []).flatMap((d) => d.statement.warnings).filter((w) => !(pdf && w.includes(CASH_OFF)));
    const note = reading() ? readingNote(pdf?.data.state, null) || "A model is reading it again. Every answer is kept." : "";
    slot("notes").innerHTML = [
      failure ? problem(failure) : "",
      note ? notice(`<span>${escapeHtml(note)}</span>`) : "",
      pdf?.data.lastFailure ? problem(`${pdf.data.lastFailure.reason === "resting" ? "Not read again" : "The last read failed"}: ${pdf.data.lastFailure.summary}`) : "",
      warnings.length ? notice(`<span>${warnings.map(escapeHtml).join("<br>")}</span>`) : "",
      claimed(),
      busy ? `<small>${escapeHtml(busy)}</small>` : previewing ? "<small>Working out what the import would do</small>" : "",
    ].join("");
  };

  /** Nothing to tick because another file holds every entry: say so, and the way out. */
  const claimed = (): string => {
    const { importable, duplicates } = reviewEmptiness(live());
    return !importable && duplicates ? notice("<span>Every entry left is in another file, so there is nothing to import here. Once that file is deleted or ignored, add this one again: it is read anew.</span>") : "";
  };

  /** Where the file lies now: moved to staged/ or parsed/ once read. */
  const filePath = (): string | null => {
    const s = details?.[0]?.statement;
    return s?.storedPath ?? s?.sourcePath ?? (key.startsWith("~") ? null : key);
  };

  /** The file, a link to open it, and the final JSON under it. */
  const renderFile = (): void => {
    const file = filePath();
    const name = key.startsWith("~") ? "From Trading 212's feed" : basename(key);
    slot("file").innerHTML = file
      ? `<button type="button" class="st-file-link" data-action="open-file" title="Open it in its own app">${escapeHtml(name)}</button><small class="rv-quiet">${escapeHtml(file.replace(/[\\/][^\\/]*$/, ""))}</small><div class="ui-actions">${button({ label: "Open", action: "open-file", hint: "Open it in its own app (xdg-open)." })}${button({ label: "Show in folder", action: "reveal-file" })}</div>`
      : `<strong>${escapeHtml(name)}</strong><small class="rv-quiet">No file: read from the provider.</small>`;

    const final = pdf?.data.final ?? null;
    const by = pdf ? (final?.fixed ? "with your fixes" : (final?.by ?? "")) : "read by code";
    const tools = pdf && canFix() && pane.kind === "file" ? `<span class="rv-space"></span>${button({ label: "Edit", action: "edit-json", hint: "Fix the final JSON by hand." })}${button({ label: "Compare with models", action: "compare", hint: "The final beside each model's reading: take a row across with ←." })}` : "";
    slot("json-head").innerHTML = `<small>Final JSON${by ? ` · ${escapeHtml(by)}` : ""}</small>${tools}`;
    if (pdf) {
      const marked = pane.kind === "entry" ? pane.at : null;
      slot("json").innerHTML = final ? jsonHtml({ transactions: final.transactions }, "transactions", marked) : "<span>Nothing was read yet</span>";
      if (marked !== null) slot("json").querySelector("mark")?.scrollIntoView({ block: "center" });
    } else {
      const lines = (d: StatementDetail): unknown[] => d.lines.map((l) => ({ date: new Date(l.postedAt).toISOString().slice(0, 10), description: l.description, amount: l.amount, currency: l.currencyCode, ...(l.balanceAfter === null ? {} : { balanceAfter: l.balanceAfter }) }));
      const all = details ?? [];
      slot("json").innerHTML = jsonHtml(all.length === 1 ? { lines: lines(all[0]) } : { statements: all.map((d) => ({ account: d.statement.accountNumber ?? d.statement.accountName, lines: lines(d) })) });
    }
  };

  const head = (): string => {
    const { place, previous, next } = placeIn(key, waitingKeys(), listState("statements").order);
    const n = ticked().length;
    const making = preview?.totals.transactions ?? n;
    const waiting = waitingKeys();
    const onward = waiting.includes(key) && afterThis(key, waiting) !== null;
    const first = details?.[0]?.statement;
    const step = (label: string, to: string | null): string => button({ label, action: "step", disabled: to === null, data: { to: to ?? "" } });
    const title = key.startsWith("~") && first ? `${first.institution}, ${first.accountName}` : basename(key);
    const ok = pdf?.data.readings.filter((r) => r.outcome === "ok" && r.parsed).length ?? 0;
    const tools: ButtonSpec[] =
      pdf && pane.kind === "file"
        ? [
            { label: "Read ▾", action: "read", disabled: reading() || !!busy, hint: "Read it again with a strategy you choose. Every answer is kept to compare; a new reading is staged only if it adds up better and you have not fixed anything." },
            { label: `Compare readings${ok ? ` · ${ok}` : ""}`, action: "compare", disabled: !canFix(), hint: "The final beside each model's reading: take a row across with ←." },
          ]
        : [];
    const main: ButtonSpec[] =
      pane.kind === "compare"
        ? [{ label: "Cancel", action: "cancel" }, { label: "Save final", kind: "main", action: "save-compare", disabled: !compareChanged(pane.s) || !!busy, hint: "Stage the statement again from this final. Entries already imported or skipped stay as they are." }]
        : pane.kind === "json"
          ? [{ label: "Cancel", action: "cancel" }, { label: "Save final", kind: "main", action: "save-json", disabled: !!busy, hint: "Stage the statement again from this JSON. Entries already imported or skipped stay as they are." }]
          : !live().length || !selectable().size
            ? []
            : [{ label: `Import ${making}${onward ? " and next" : ""}`, kind: "main", action: "import", disabled: !n || making === 0 || !!busy || previewing || pane.kind === "entry", hint: "Book the ticked entries. Accounts the import needs are created." }];
    return `<div class="rv-bar">${path("Statements", formatAddress({ view: "statements", item: null }), title)}<span class="rv-space"></span><small>${escapeHtml(place)}</small>${step("Previous", previous)}${step("Next", next)}</div>
      <div class="rv-bar rv-tools"><span class="rv-space"></span>${tools.map(button).join("")}${main.map(button).join("")}</div>`;
  };

  // ---- The page's blocks ----

  const block = (label: string, body: string, actions: ButtonSpec[] = [], more = "", tone: "" | "open" | "bad" = ""): string =>
    `<section class="rv-block${tone ? ` is-${tone}` : ""}"><h2>${escapeHtml(label)}</h2><div class="rv-block-body">${body}</div><div class="ui-actions">${actions.map(button).join("")}</div>${more ? `<div class="rv-more">${more}</div>` : ""}</section>`;

  const value = (main: string, note = "", cls = ""): string => `<p class="${cls}">${escapeHtml(main)}</p>${note ? `<small>${escapeHtml(note)}</small>` : ""}`;

  const pageHtml = (): string => {
    const all = details ?? [];
    if (all.every((d) => !d.lines.length) && !pdf?.data.final?.transactions.length) {
      const broken = all.find((d) => d.statement.parseError)?.statement.parseError;
      return `${emptyList(broken ? "This file could not be read" : "No entries in this file", broken ?? (pdf ? "Read it again with another strategy: Read ▾ above." : "Drop the file again to read it anew."))}${detailsHtml()}`;
    }
    return `${accountGroups(all).map(accountHtml).join("")}${periodHtml()}${cashHtml()}${entriesHtml()}${detailsHtml()}`;
  };

  // -- Account --

  const accountHtml = (group: StatementDetail[]): string => {
    const s = group[0].statement;
    const statementIds = group.map((d) => d.statement.id);
    const described: PreviewAccount | undefined = preview?.accounts.find((a) => a.statementIds.some((id) => statementIds.includes(id)));
    const ignored = group.every((d) => d.statement.status === "ignored");
    const known = described ? described.resolution === "existing" : !!s.accountId;
    const name = described?.name ?? s.resolvedAccountName ?? s.accountName;
    const sourceRoot = roots.find((r) => r.source === s.source);
    const choice = statementIds.map((id) => rootChoices[id]).find(Boolean) ?? "";
    const institutions = `<label class="ui-labelled">Institution<select class="ui-field" data-root="${escapeHtml(statementIds.join(","))}" aria-label="Institution of ${escapeHtml(name)}"><option value="">${escapeHtml(sourceRoot?.name ?? s.institution)}${sourceRoot ? "" : " (new)"}</option>${roots
      .filter((r) => r.source === null)
      .map((r) => `<option value="${escapeHtml(r.id)}"${r.id === choice ? " selected" : ""}>${escapeHtml(r.name)}</option>`)
      .join("")}</select></label>`;
    const suggestions: ButtonSpec[] = !known && s.accountNumber ? (described?.suggestions ?? []).map((x) => ({ label: `No, it is ${x.name}`, action: "adopt", data: { account: x.id, source: s.source, number: s.accountNumber! } })) : [];
    const choose: ButtonSpec[] = s.accountNumber && !ignored ? [{ label: known ? "Another account" : "Choose an account", action: "choose-account", data: { source: s.source, number: s.accountNumber }, hint: "The number is written on the account, so the next files go there too." }] : [];
    const said = ignored ? "Ignored" : known ? `Goes into ${name}` : "New: the import creates it";
    const body = `${value(said, [s.institution, s.accountNumber].filter(Boolean).join(" · "), known || ignored ? "" : "ui-state-waiting")}${ignored ? "" : `<div class="st-institution">${institutions}</div>`}`;
    return block(group.length > 1 || accountGroups(details ?? []).length > 1 ? `Account · ${s.accountNumber ?? s.accountName}` : "Account", body, [...suggestions, ...choose], "", known || ignored ? "" : "open");
  };

  // -- Period --

  const periodHtml = (): string => {
    const all = live();
    if (!all.length) return "";
    const start = all.map((d) => d.statement.periodStart).filter(Boolean).sort()[0] ?? null;
    const end = all.map((d) => d.statement.periodEnd).filter(Boolean).sort().pop() ?? null;
    const period = periodOf([start], [end]);
    const outside = outsidePeriod(all.flatMap((d) => d.lines), start, end);
    if (!period) return block("Period", value("No period was read", "Entries are dated one by one, so they import all the same."), [], "", "open");
    return block("Period", value(period, outside ? `${outside} ${outside === 1 ? "entry is" : "entries are"} dated outside it: check the dates.` : ""), [], "", outside ? "bad" : "");
  };

  // -- Cash --

  const cashCells = (c: CashCheck, currency: string, startWords: string): string => {
    const cellOf = (label: string, amount: string, cls = ""): string => `<div><small>${escapeHtml(label)}</small><p class="${cls}">${escapeHtml(amount)}</p></div>`;
    return `<div class="rv-totals">${cellOf("Printed at the end", money(c.closing, currency))}${cellOf(startWords, money(c.worksOut, currency))}${cellOf(c.off ? "Difference" : "They match", c.off ? `${c.off > 0 ? "+" : "−"}${money(Math.abs(c.off), currency)}` : "✓", c.off ? "is-bad" : "ui-state-done")}</div>`;
  };

  const cashHtml = (): string => {
    if (pdf) {
      const h = pdf.data.header;
      const c = cashCheck(h?.openingCash, h?.closingCash, movedBy(finalRows()));
      if (!c) return block("Cash", value("No start or end cash was read", "Without them nothing checks the entries."), [], "", "open");
      const words = `${money(c.opening, "USD")} at the start ${c.moved < 0 ? "−" : "+"} ${money(Math.abs(c.moved), "USD")} of entries`;
      return block("Cash", cashCells(c, "USD", "Start + the entries"), [], `<small>${escapeHtml(words)}${c.off ? `. ${escapeHtml(cashWhy(c))}` : ""}</small>`, c.off ? "bad" : "");
    }
    return accountGroups(live())
      .map((group) => {
        const s = group[0].statement;
        const c = cashCheck(s.openingBalance, s.closingBalance, group.flatMap((d) => d.lines).reduce((n, l) => n + l.amount, 0));
        if (!c) return "";
        const label = accountGroups(live()).length > 1 ? `Balance · ${s.accountNumber ?? s.accountName}` : "Balance";
        return block(label, cashCells(c, s.currencyCode, "Start + the entries"), [], c.off ? `<small>${escapeHtml(cashWhy(c))}</small>` : "", c.off ? "bad" : "");
      })
      .join("");
  };

  // -- Entries --

  const blockedBy = (id: string): string => preview?.errors.find((e) => e.lineId === id)?.error ?? "";

  const check = (id: string, label: string): string =>
    `<input type="checkbox" class="ui-check" data-line-id="${escapeHtml(id)}" aria-label="Import ${escapeHtml(label)}"${selected.has(id) ? " checked" : ""} />`;

  const why = (line: StatementLine, blocked: string): string => {
    const reason = blocked || line.importError || "";
    if (!reason) return "";
    const rate = /rate/i.test(reason) ? ` <a href="${formatAddress({ view: "fxRates", item: null })}">Add the rate</a>` : "";
    return `<br><small class="ui-state-failed">${escapeHtml(reason)}</small>${rate}`;
  };

  /** What the entry is: its type and category to choose, or what holds it. */
  const whatItIs = (line: StatementLine, can: boolean, blocked: string, missing: boolean): string => {
    if (missing) return `<span class="rv-offer"><span class="ui-state-waiting">No amount read</span>${button({ label: "Fix", kind: "main", action: "edit-entry", data: { line: line.id }, hint: "Type the amount the statement prints." })}</span>`;
    if (blocked || line.status === "error") return `<span class="ui-state-failed">Cannot import</span>${why(line, blocked)}`;
    const trade = tradeOf(line);
    if (line.status === "imported") return `<span class="ui-state-done">Imported</span>`;
    if (line.status === "skipped") return `<span class="rv-quiet">Skipped</span>`;
    if (line.status === "duplicate") return `<span class="rv-quiet" title="The same entry is in another file">In another file</span>`;
    if (line.status === "informational") return `<span class="rv-quiet">Nothing to book</span>`;
    if (trade) return `<span class="rv-quiet">${trade.side === "buy" ? "Trade: cash to securities" : "Trade: securities to cash"}</span>`;
    if (!can) return "";
    const type = edits[line.id]?.type ?? line.suggestedType ?? (line.amount < 0 ? "expense" : "income");
    const category = edits[line.id]?.category ?? line.suggestedCategory ?? "";
    return `<div class="st-kind"><select class="ui-field" data-type-for="${escapeHtml(line.id)}" aria-label="Type of ${escapeHtml(line.description)}">${["expense", "income", "transfer"].map((t) => `<option${t === type ? " selected" : ""}>${t}</option>`).join("")}</select><input class="ui-field" data-category-for="${escapeHtml(line.id)}" value="${escapeHtml(category)}" placeholder="Category" aria-label="Category of ${escapeHtml(line.description)}" /></div>`;
  };

  const lineHtml = (line: StatementLine, ids: Set<string>, linked: Map<string, number>): string => {
    const at = linked.get(line.id);
    if (pane.kind === "entry" && pane.lineId === line.id) return entryEditor(pane);
    const can = ids.has(line.id);
    const blocked = blockedBy(line.id);
    const missing = !done(line) && missingAmount(line);
    const label = tradeLabel(tradeOf(line));
    const open = missing || !!blocked || line.status === "error";
    const editable = at !== undefined && !done(line) && canFix() && pane.kind === "file";
    return `<tr class="${open ? "rv-left" : can ? "" : "rv-quiet"}">
      <td>${can ? check(line.id, line.description) : ""}</td>
      <td class="rv-date">${escapeHtml(day(line.postedAt))}</td>
      <td><span class="rv-printed">${escapeHtml(line.description)}</span>${label ? `<br><small>${escapeHtml(label)}</small>` : ""}</td>
      <td class="rv-what">${whatItIs(line, can, blocked, missing)}</td>
      <td class="ui-number">${escapeHtml(money(line.amount, line.currencyCode))}</td>
      <td class="ui-number">${editable && !missing ? button({ label: "Edit", action: "edit-entry", data: { line: line.id }, hint: "Fix how this entry was read, or take it out." }) : ""}</td>
    </tr>`;
  };

  const transferHtml = (match: TransferMatch, local: Set<string>, ids: Set<string>): string => {
    const side = localMatchSide(match, local);
    const can = side !== null && ids.has(side);
    const blocked = side ? blockedBy(side) : "";
    const known = match.status === "auto" || match.status === "linked";
    const chosen = side ? (edits[side]?.counterpart ?? "") : "";
    const other = can
      ? `<select class="ui-field" data-counterpart-for="${escapeHtml(side!)}" aria-label="Other account"><option value="">${known ? "As matched" : "As expense or income"}</option>${accounts.map((a) => `<option value="${escapeHtml(a.id)}"${a.id === chosen ? " selected" : ""}>${escapeHtml(a.name)}</option>`).join("")}</select>`
      : "";
    const status = match.debit.status === "imported" || match.credit.status === "imported" ? `<span class="ui-state-done">Imported</span>` : `<span class="rv-quiet">${known ? "Transfer" : `Maybe a transfer, ${Math.round(match.confidence * 100)}%`}</span>`;
    return `<tr class="${blocked ? "rv-left" : can ? "" : "rv-quiet"}">
      <td>${can ? check(side!, match.debit.description) : ""}</td>
      <td class="rv-date">${escapeHtml(day(match.debit.postedAt))}</td>
      <td>${escapeHtml(match.debitAccountName ?? "Out")} → ${escapeHtml(match.creditAccountName ?? "In")}<br><small class="rv-printed">${escapeHtml(match.debit.description)}</small>${match.reason ? `<br><small>${escapeHtml(match.reason)}</small>` : ""}</td>
      <td class="rv-what"><div class="st-kind">${status}${other}</div>${blocked ? `<small class="ui-state-failed">${escapeHtml(blocked)}</small>` : ""}</td>
      <td class="ui-number">${escapeHtml(money(Math.abs(match.debit.amount), match.debit.currencyCode))}</td>
      <td></td>
    </tr>`;
  };

  const entriesHtml = (): string => {
    const all = details ?? [];
    const ids = selectable();
    const linked = links();
    const local = new Set(all.flatMap((d) => d.lines.map((l) => l.id)));
    const matches = liveMatches(all);
    const matched = matchedLineIds(matches);
    const groups = accountGroups(all);
    const bodies = groups.map((group) => {
      const lines = group.flatMap((d) => d.lines);
      const mine = new Set(lines.map((l) => l.id));
      // A transfer is one row, under the account the money leaves (or the only one here).
      const transfers = matches.filter((m) => (mine.has(m.debitLineId) ? true : mine.has(m.creditLineId) && !local.has(m.debitLineId)));
      const entries: { at: number; html: string }[] = [
        ...lines.filter((l) => !matched.has(l.id)).map((l) => ({ at: l.postedAt, html: lineHtml(l, ids, linked) })),
        ...transfers.map((m) => ({ at: m.debit.postedAt, html: transferHtml(m, local, ids) })),
      ].sort((a, b) => a.at - b.at);
      let shown = "";
      const months = new Set(entries.map((e) => month(e.at))).size > 1;
      const own = lines.filter((l) => ids.has(l.id));
      const allOn = own.length > 0 && own.every((l) => selected.has(l.id));
      const some = !allOn && own.some((l) => selected.has(l.id));
      const s = group[0].statement;
      const heading =
        groups.length > 1
          ? `<tr class="st-account"><td>${own.length ? `<input type="checkbox" class="ui-check" data-group="${escapeHtml(own.map((l) => l.id).join(","))}" aria-label="Import every entry of ${escapeHtml(s.accountName)}"${allOn ? " checked" : ""}${some ? " data-some" : ""} />` : ""}</td><td colspan="5"><strong>${escapeHtml(s.resolvedAccountName ?? s.accountName)}</strong> <small class="rv-quiet">${escapeHtml(s.accountNumber ?? "")}</small></td></tr>`
          : "";
      const body = entries
        .map((e) => {
          const m = month(e.at);
          const row = months && m !== shown ? `<tr class="st-month"><td></td><td colspan="5">${escapeHtml(m)}</td></tr>` : "";
          shown = m;
          return row + e.html;
        })
        .join("");
      const none = body ? "" : `<tr class="rv-quiet"><td></td><td colspan="5"><small>Its entries are the transfers shown with the other account.</small></td></tr>`;
      return `<tbody>${heading}${body || none}</tbody>`;
    });
    // A new entry, typed in: the row under the table.
    const adding = pane.kind === "entry" && pane.lineId === null ? `<tbody>${entryEditor(pane)}</tbody>` : "";
    const total = all.flatMap((d) => d.lines).length;
    const left = all.flatMap((d) => d.lines).filter((l) => !done(l) && l.status !== "informational" && l.status !== "duplicate").length;
    const open = openEntries();
    const settle = open.length && canFix() && pane.kind === "file" ? button({ label: `Settle ${open.length} open ${open.length === 1 ? "entry" : "entries"}`, action: "settle", hint: "Go through the entries read without an amount, one at a time." }) : "";
    const n = ticked().length;
    const tools: ButtonSpec[] = [
      ...(ids.size
        ? [
            { label: "Tick all", action: "tick-all", disabled: n === ids.size },
            { label: "Untick all", action: "untick-all", disabled: !n },
            { label: "Skip ticked", action: "skip", disabled: !n || !!busy, hint: "Leave the ticked entries out for good; they no longer wait for you." },
          ]
        : []),
      ...(pdf && canFix() && pane.kind === "file" ? [{ label: "Add an entry", action: "add-entry", hint: "An entry the model missed, as the statement prints it." }] : []),
    ];
    return `<section class="rv-block rv-block-lines"><div class="rv-block-top"><h2>Entries</h2><small>${left ? `${left} of ${total} to import` : `${total} ${total === 1 ? "entry" : "entries"}, none left`}</small><span class="rv-space"></span>${settle}</div>
      <table class="rv-lines st-entries"><thead><tr><th><span class="sr-only">Import</span></th><th>Date</th><th>Printed</th><th>What it is</th><th class="ui-number">Amount</th><th><span class="sr-only">Edit</span></th></tr></thead>${bodies.join("")}${adding}</table>
      <div class="ui-actions">${tools.map(button).join("")}</div>
      ${all.some((d) => d.lines.some((l) => isUnbookableTrade(l) && !missingAmount(l))) ? `<p class="ui-note">Trades with nothing to book were read before trades kept their details, or moved no cash.</p>` : ""}</section>`;
  };

  /** The entry opened where it stands: the fields as read, the cash as they make it. */
  const entryEditor = (p: Extract<Pane, { kind: "entry" }>): string => {
    const field = ([name, label, kind]: (typeof ENTRY_FIELDS)[number]): string => {
      const v = p.draft[name];
      if (kind === "action")
        return `<label class="ui-labelled">${label}<select class="ui-field" data-entry="${name}">${[...new Set([...ACTIONS, v].filter(Boolean))].map((a) => `<option${a === v ? " selected" : ""}>${escapeHtml(a)}</option>`).join("")}</select></label>`;
      return `<label class="ui-labelled">${label}<input class="ui-field" type="${kind === "date" ? "date" : "text"}"${kind === "number" ? ' inputmode="decimal"' : ""} autocomplete="off" data-entry="${name}" value="${escapeHtml(v)}" /></label>`;
    };
    const remove = p.at === null ? "" : button({ label: "Remove entry", kind: "danger", action: "drop-entry", hint: "Take the entry out of the final, for one the model made up or read twice." });
    return `<tr class="rv-line-open"><td colspan="6">
        <div class="st-entry"><small>${p.at === null ? "A new entry, as printed" : "As read"}</small><div class="rv-edit st-entry-edit">${ENTRY_FIELDS.map(field).join("")}</div></div>
        <div class="rv-line-foot">${remove}<span class="rv-sum" data-slot="entry-cash" aria-live="polite">${entryCash(p)}</span><span class="rv-space"></span>${button({ label: "Cancel", action: "cancel" })}${button({ label: "Done", kind: "main", action: "save-entry", disabled: !!busy, hint: "Stage the statement again from the final with this entry. Entries already imported or skipped stay as they are." })}</div>
      </td></tr>`;
  };

  /** The cash with the entry as typed. */
  const entryCash = (p: Extract<Pane, { kind: "entry" }>): string => {
    const out = rowOf(p.draft, p.at === null ? null : finalRows()[p.at]);
    if ("error" in out) return `<span class="ui-state-failed">${escapeHtml(out.error)}</span>`;
    const h = pdf?.data.header;
    const c = cashCheck(h?.openingCash, h?.closingCash, movedBy(withRow(finalRows(), p.at, out.row)));
    if (!c) return "";
    return c.off ? `<span class="ui-state-waiting">The cash would be off by ${escapeHtml(money(c.off, "USD"))}</span>` : `<span class="ui-state-done">The cash would add up</span>`;
  };

  /** A PDF entry read without an amount. */
  const missingAmount = (l: StatementLine): boolean => {
    const at = links().get(l.id);
    return at !== undefined && noAmount(finalRows()[at]);
  };

  // -- Details --

  const detailsHtml = (): string => {
    const all = details ?? [];
    const first = all[0]?.statement;
    const failed = pdf?.data.readings.filter((r) => r.outcome !== "ok") ?? [];
    const ok = pdf?.data.readings.filter((r) => r.outcome === "ok" && r.parsed).length ?? 0;
    const by = pdf ? (pdf.data.final?.fixed ? "Fixed by you" : (pdf.data.final?.by ?? "Not read yet")) : extractedBy(first?.parsed) || "Read by code";
    const rows: [string, string | null | undefined, string?][] = [
      ["Read by", by],
      pdf ? ["Readings", `${ok} usable${failed.length ? `, ${failed.length} gave none` : ""}`] : ["Rows", parsedRowsSummary(first?.parsed)],
      ["File", filePath(), "rv-path"],
      ["Added", first ? when(first.createdAt) : null],
      [all.length === 1 ? "Statement" : "Statements", all.map((d) => d.statement.id).join(", "), "rv-path"],
    ];
    const dl = `<dl>${rows
      .filter(([, v]) => v)
      .map(([k, v, cls]) => `<dt>${escapeHtml(k)}</dt><dd class="${cls ?? ""}">${escapeHtml(v!)}</dd>`)
      .join("")}</dl>`;
    const calls = failed.length
      ? `<details><summary>Calls that gave no reading</summary><ul>${failed.map((r) => `<li><small>${escapeHtml(`${r.modelId} (${r.model}): ${r.outcome.replace(/_/g, " ")}${r.error ? `, ${r.error}` : ""}`)}</small></li>`).join("")}</ul></details>`
      : "";
    const actions: ButtonSpec[] = [
      ...(live().length ? [{ label: "Ignore file", action: "ignore", hint: "Nothing more from it is imported. What was imported stays." }] : []),
      ...(all.length ? [{ label: "Delete", kind: "danger" as const, action: "delete", hint: "Imported transactions are kept. Add the file again to read it anew." }] : []),
    ];
    return `<section class="rv-block rv-block-details"><h2>Details</h2><div class="rv-details">${dl}${calls}</div><div class="ui-actions">${actions.map(button).join("")}</div></section>`;
  };

  // ---- Edit the final JSON ----

  const jsonEditHtml = (text: string): string =>
    `<div class="rv-compare-head"><h2>Final JSON</h2></div>
    <textarea class="ui-field rv-json-text st-json-text" data-json-text spellcheck="false" aria-label="Final JSON">${escapeHtml(text)}</textarea>
    <p class="ui-note">A list of transactions, each with its date (YYYY-MM-DD), action, and its debit, credit or tax withheld as printed. Saving stages the statement again from it; entries already imported or skipped stay as they are.</p>`;

  /** The rows of typed JSON: a list, or an object with \`transactions\`. */
  const rowsOfText = (text: string): Row[] | string => {
    let value: unknown;
    try {
      value = JSON.parse(text);
    } catch (e) {
      return `It is not JSON: ${errorText(e)}`;
    }
    const list = Array.isArray(value) ? value : (value as { transactions?: unknown } | null)?.transactions;
    if (!Array.isArray(list)) return "It needs a list of transactions";
    const bad = list.findIndex((r) => !r || typeof r !== "object" || !/^\d{4}-\d{2}-\d{2}$/.test(String((r as Row).date ?? "")));
    return bad < 0 ? (list as Row[]) : `Transaction ${bad + 1} has no date as YYYY-MM-DD`;
  };

  // ---- Compare with the models ----

  const startCompare = (): CompareState | null => {
    if (!pdf?.data.final) return null;
    const final: Column = { id: "final", label: "Final", note: "", current: true, checks: [], rows: finalRows(), rawText: null, inputText: null };
    const readings = columnsOf(pdf.data.readings, null, when);
    const chosen = readings.length ? 0 : -1;
    return { final, readings, chosen, cmp: compare(chosen < 0 ? [final] : [final, readings[chosen]]), showSame: false };
  };

  /** A row's pick when nothing is taken across: the final's own. */
  const kept = (cells: (number | null)[]): number | null => (cells[0] !== null ? 0 : null);
  const compareChanged = (s: CompareState): boolean => s.cmp.rows.some((r) => r.pick !== kept(r.cells));

  const compareHtml = (s: CompareState): string => {
    const choice =
      s.chosen < 0
        ? `<span class="rv-quiet">No model reading is stored for it</span>`
        : `<select class="ui-field" data-choose-reading aria-label="Model reading">${s.readings.map((r, i) => `<option value="${i}"${i === s.chosen ? " selected" : ""}>${escapeHtml(`${r.label} · ${r.note}`)}${r.checks.length ? " · does not add up" : ""}</option>`).join("")}</select>`;
    const take = (label: string, row: number, on: boolean): string => `<button type="button" class="rv-take" data-action="take" data-row="${row}" aria-pressed="${on}" title="${escapeHtml(label)}" aria-label="${escapeHtml(label)}">←</button>`;
    const body = s.cmp.rows
      .map((row, i) => ({ row, i }))
      .filter(({ row }) => s.showSame || !row.same || row.pick !== kept(row.cells))
      .map(({ row, i }) => {
        const mine = row.pick === null ? undefined : cell(s.cmp, row, row.pick);
        const theirs = s.chosen < 0 ? undefined : cell(s.cmp, row, 1);
        const taken = row.pick !== kept(row.cells);
        const label = theirs ? `Use ${rowWords(theirs)}` : "Leave this out, as the model did";
        return `<tr class="${row.same ? "" : "rv-differs"}"><th>${i + 1}</th><td class="${mine ? "" : "rv-quiet"}">${mine ? escapeHtml(rowWords(mine)) : "left out"}${taken ? ` ${button({ label: "Keep mine", action: "untake", data: { row: String(i) } })}` : ""}</td><td>${row.same || s.chosen < 0 ? "" : take(label, i, taken)}</td><td class="${theirs ? "" : "rv-quiet"}">${theirs ? escapeHtml(rowWords(theirs)) : "none"}</td></tr>`;
      })
      .join("");
    const differ = s.cmp.rows.filter((r) => !r.same).length;
    const h = pdf?.data.header;
    const { moved, off } = cash(s.cmp, h?.openingCash ?? null, h?.closingCash ?? null);
    const sum =
      off === null
        ? `<span class="rv-quiet">The rows kept move ${escapeHtml(money(moved, "USD"))}; no start or end cash was read to check them.</span>`
        : off === 0
          ? `<span class="ui-state-done">The final adds up: ${escapeHtml(money(h!.openingCash!, "USD"))} at the start and the entries make the ${escapeHtml(money(h!.closingCash!, "USD"))} printed at the end</span>`
          : `<span class="ui-state-waiting">The cash is off by ${escapeHtml(money(off, "USD"))}</span>`;
    const checks = s.chosen < 0 ? "" : s.readings[s.chosen].checks;
    return `<div class="rv-compare-head"><h2>Final JSON and the model readings</h2></div>
      <table class="rv-lines rv-merge">
        <thead><tr><th>${differ} differ</th><th>Final <small>what is staged</small></th><th></th><th>${choice}</th></tr></thead>
        <tbody>${body || `<tr><td colspan="4" class="rv-quiet">The final and this reading say the same.</td></tr>`}</tbody>
      </table>
      <div class="ui-actions">${button({ label: s.showSame ? "Only what differs" : "Show everything", action: "show-same" })}</div>
      <p class="rv-sum">${sum}${checks && checks.length ? `<br><small>This reading, as the server checked it: ${escapeHtml(checks.join(" · "))}</small>` : ""}</p>
      <p class="ui-note">Take a row across with ←. Model readings never change, so you can always go back to one.</p>`;
  };

  // ---- Focus across redraws ----

  const FOCUSABLE = ["data-line-id", "data-type-for", "data-category-for", "data-counterpart-for", "data-root", "data-group", "data-entry", "data-json-text"];
  const focusMark = (): { selector: string; caret: number | null } | null => {
    const e = document.activeElement as HTMLInputElement | null;
    if (!e || !view.contains(e)) return null;
    const attribute = FOCUSABLE.find((a) => e.hasAttribute(a));
    if (!attribute) return null;
    return { selector: `[${attribute}="${CSS.escape(e.getAttribute(attribute)!)}"]`, caret: e.type === "text" ? e.selectionStart : null };
  };
  const restore = (mark: ReturnType<typeof focusMark>): void => {
    if (!mark) return;
    const e = view.querySelector<HTMLInputElement>(mark.selector);
    e?.focus({ preventScroll: true });
    if (e && mark.caret !== null && e.type === "text") e.setSelectionRange(mark.caret, mark.caret);
  };

  // ---- Loading ----

  const loadReadings = async (): Promise<void> => {
    const statement = pdfStatement();
    window.clearTimeout(readingsTimer);
    if (!statement) {
      pdf = null;
      return;
    }
    const res = await api.statementReadings(statement.statement.id);
    if (closed) return;
    if (!res.success || !res.data) throw new Error(res.error ?? "the server did not say");
    const was = pdf?.data.reading;
    pdf = { statementId: statement.statement.id, data: res.data };
    if (res.data.reading)
      readingsTimer = window.setTimeout(() => {
        void loadReadings()
          .then(() => (closed ? undefined : render()))
          .catch(() => {});
      }, READING_MS);
    // Done reading: the entries may have been staged again from its answer.
    else if (was) void load();
  };

  const load = async (): Promise<void> => {
    try {
      const got = await loadFile(key);
      if (closed) return;
      if (!got) {
        details = null;
        slot("head").innerHTML = `<div class="rv-bar rv-tools">${path("Statements", formatAddress({ view: "statements", item: null }), "Not found")}</div>`;
        slot("doc").innerHTML = emptyList("This file has no statements any more", "It may have been deleted, or be read again now.");
        (view.querySelector(".rv-source") as HTMLElement).hidden = true;
        return;
      }
      details = got;
      // What can be imported starts ticked: it is what the user usually wants.
      selected = selectable();
      failure = "";
      await loadReadings().catch((e) => {
        failure = `Could not load the readings: ${errorText(e)}`;
      });
      render();
      await runPreview();
    } catch (e) {
      failure = `Could not load the file: ${errorText(e)}`;
      renderNotes();
    }
  };

  // ---- What the import would do ----

  const batch = (action: "import" | "skip"): StatementImportBatchEntry[] => {
    const owner = new Map<string, string>();
    for (const d of live()) for (const l of d.lines) owner.set(l.id, d.statement.id);
    const byStatement = new Map<string, StatementImportLine[]>();
    for (const id of ticked()) {
      const statement = owner.get(id);
      if (!statement) continue;
      const e = edits[id] ?? {};
      const category = e.category?.trim();
      const line: StatementImportLine = { id, action, ...(action === "import" && e.type ? { type: e.type as StatementImportLine["type"] } : {}), ...(action === "import" && category ? { category } : {}), ...(action === "import" && e.counterpart ? { counterpartAccountId: e.counterpart } : {}) };
      byStatement.set(statement, [...(byStatement.get(statement) ?? []), line]);
    }
    return [...byStatement].map(([id, lines]) => ({ id, lines, autoLink: true, ...(rootChoices[id] ? { rootId: rootChoices[id] } : {}) }));
  };

  let token = 0;
  let timer = 0;
  const schedulePreview = (): void => {
    window.clearTimeout(timer);
    previewing = true;
    renderNotes();
    timer = window.setTimeout(() => void runPreview(), PREVIEW_MS);
  };
  const runPreview = async (): Promise<void> => {
    const entries = batch("import");
    const mine = ++token;
    if (!entries.length) {
      preview = null;
      previewing = false;
      return render();
    }
    previewing = true;
    renderNotes();
    try {
      const res = await api.previewStatements(entries);
      if (mine !== token || closed) return;
      if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
      preview = res.data;
      failure = "";
    } catch (e) {
      if (mine !== token || closed) return;
      preview = null;
      failure = `Could not work out what the import would do: ${errorText(e)}`;
    }
    previewing = false;
    render();
  };

  // ---- Changing ----

  const during = async (words: string, work: () => Promise<boolean>): Promise<boolean> => {
    if (busy) return false;
    busy = words;
    failure = "";
    render();
    let done = false;
    try {
      done = await work();
    } catch (e) {
      failure = `${words}: ${errorText(e)}`;
    }
    busy = "";
    if (!closed) render();
    return done;
  };

  const ok = <T>(res: { success: boolean; error?: string | null; data?: T }): T | undefined => {
    if (!res.success) throw new Error(res.error ?? "the server refused");
    return res.data;
  };

  /** Leaves for the next file that needs the user, or the list. */
  const onward = async (next: string | null): Promise<void> => {
    await loadFiles().catch(() => {});
    if (closed) return;
    goTo("statements", next && waitingKeys().includes(next) ? next : null);
  };

  const run = async (action: "import" | "skip"): Promise<void> => {
    const entries = batch(action);
    const n = entries.reduce((sum, e) => sum + e.lines.length, 0);
    if (!n) return;
    const waiting = waitingKeys();
    const next = waiting.includes(key) ? afterThis(key, waiting) : null;
    const done = await during(action === "import" ? "Importing" : "Skipping", async () => {
      ok(await api.importStatements(entries));
      return true;
    });
    if (!done) return;
    toast(`${n} ${n === 1 ? "entry" : "entries"} ${action === "import" ? "imported" : "skipped"}`, "ok");
    if (action === "import" && next) return onward(next);
    await loadFiles().catch(() => {});
    await load();
  };

  const setIdentity = async (account: string, source: string, number: string): Promise<void> => {
    const done = await during("Setting the account", async () => {
      ok(await api.setAccountIdentity({ id: account, source, externalId: number }));
      return true;
    });
    if (done) {
      toast(`${number} now belongs to that account`, "ok");
      await load();
    }
  };

  const closePane = (): void => {
    release?.();
    release = null;
    pane = { kind: "file" };
  };

  /** Opens a pane that holds typing: leaving it unsaved asks first. */
  const openPane = (next: Pane, changed: () => boolean): void => {
    closePane();
    pane = next;
    release = guardForm(changed);
    failure = "";
    render();
  };

  const openEntry = async (lineId: string | null, at: number | null): Promise<void> => {
    if (!(await mayLeave())) return;
    const draft = draftOf(at === null ? null : finalRows()[at]);
    const before = JSON.stringify(draft);
    const p: Pane = { kind: "entry", at, lineId, draft, before };
    openPane(p, () => pane === p && JSON.stringify(p.draft) !== before);
    slot("doc").querySelector<HTMLElement>(".rv-line-open .ui-field")?.focus();
  };

  /** Stages the statement again from [rows]; true once the server took them. */
  const saveFinal = async (choice: { readingId: string } | { transactions: Row[] }, words: string): Promise<boolean> => {
    if (!pdf) return false;
    const { statementId } = pdf;
    let warnings: string[] = [];
    const saved = await during(words, async () => {
      warnings = ok(await api.chooseStatementReading(statementId, choice))?.warnings ?? [];
      return true;
    });
    if (!saved) return false;
    const off = warnings.filter((w) => w.includes(CASH_OFF)).length;
    toast(off ? "Staged again; the cash still does not add up" : "Staged again", off ? "err" : "ok");
    closePane();
    await loadFiles().catch(() => {});
    await load();
    return true;
  };

  /** Opens the next entry read without an amount, while settling. */
  const settleNext = async (): Promise<void> => {
    const next = openEntries()[0];
    if (!settling || !next) {
      if (settling) toast("Every entry has its amount", "ok");
      settling = false;
      return;
    }
    await openEntry(next.line.id, next.at);
  };

  const act: Record<string, (d: DOMStringMap, pressed: HTMLElement) => unknown> = {
    step: async (d) => d.to && (await mayLeave()) && goTo("statements", d.to),
    "open-file": () => {
      const file = filePath();
      if (file) void openFile(file);
    },
    "reveal-file": () => {
      const file = filePath();
      if (file) void openFile(file, true);
    },
    read: async (_, pressed) => {
      if (!pdf) return;
      const strategy = await pickStatementStrategy(pressed, pdf.data.strategies);
      if (!strategy || closed) return;
      if (await readStatementsWith([pdf.statementId], 1, strategy)) {
        await loadReadings().catch(() => {});
        render();
      }
    },
    compare: async () => {
      if (!(await mayLeave())) return;
      const s = startCompare();
      if (!s) return;
      const p: Pane = { kind: "compare", s };
      openPane(p, () => pane === p && compareChanged(s));
    },
    "edit-json": async () => {
      if (!(await mayLeave()) || !pdf?.data.final) return;
      const text = JSON.stringify({ transactions: pdf.data.final.transactions }, null, 2);
      const p: Pane = { kind: "json", text, before: text };
      openPane(p, () => pane === p && p.text !== p.before);
      slot("doc").querySelector<HTMLElement>("[data-json-text]")?.focus();
    },
    cancel: () => {
      settling = false;
      closePane();
      render();
    },
    take: (d) => {
      if (pane.kind !== "compare") return;
      const row = pane.s.cmp.rows[Number(d.row)];
      if (row) row.pick = row.cells[1] !== null ? 1 : null;
      render();
    },
    untake: (d) => {
      if (pane.kind !== "compare") return;
      const row = pane.s.cmp.rows[Number(d.row)];
      if (row) row.pick = kept(row.cells);
      render();
    },
    "show-same": () => {
      if (pane.kind !== "compare") return;
      pane.s.showSame = !pane.s.showSame;
      render();
    },
    "save-compare": () => {
      if (pane.kind !== "compare") return;
      const { s } = pane;
      const whole = wholeColumn(s.cmp);
      return saveFinal(whole === 1 ? { readingId: s.readings[s.chosen].id } : { transactions: merged(s.cmp) }, "Saving the final");
    },
    "save-json": () => {
      if (pane.kind !== "json") return;
      const rows = rowsOfText(pane.text);
      if (typeof rows === "string") {
        failure = rows;
        return renderNotes();
      }
      return saveFinal({ transactions: rows }, "Saving the final");
    },
    "edit-entry": (d) => {
      const at = links().get(d.line ?? "");
      if (at !== undefined) return openEntry(d.line!, at);
    },
    "add-entry": () => openEntry(null, null),
    settle: () => {
      settling = true;
      return settleNext();
    },
    "save-entry": async () => {
      if (pane.kind !== "entry") return;
      const p = pane;
      const out = rowOf(p.draft, p.at === null ? null : finalRows()[p.at]);
      if ("error" in out) {
        failure = out.error;
        return renderNotes();
      }
      if (JSON.stringify(p.draft) === p.before) {
        closePane();
        render();
        return settling ? settleNext() : undefined;
      }
      if (await saveFinal({ transactions: withRow(finalRows(), p.at, out.row) }, "Saving the entry")) await settleNext();
    },
    "drop-entry": async () => {
      if (pane.kind !== "entry" || pane.at === null) return;
      if (!(await confirmDialog("Remove this entry?", "It is taken out of the final, and the statement is staged again without it. The model readings keep it, so Compare readings can bring it back.", "Remove"))) return;
      await saveFinal({ transactions: withRow(finalRows(), pane.at, null) }, "Removing the entry");
    },
    import: () => run("import"),
    skip: () => run("skip"),
    "tick-all": () => {
      selected = selectable();
      render();
      schedulePreview();
    },
    "untick-all": () => {
      selected = new Set();
      render();
      schedulePreview();
    },
    adopt: (d) => setIdentity(d.account!, d.source!, d.number!),
    "choose-account": async (d) => {
      const picked = await pickOne(
        `Which account is ${d.number}?`,
        "The number is written on it, so the next files go there too.",
        (search) => accounts.filter((a) => !search || a.name.toLowerCase().includes(search.toLowerCase())).map((a) => ({ id: a.id, title: a.name, detail: a.type })),
        "No account has that name.",
      );
      if (picked) await setIdentity(picked.id, d.source!, d.number!);
    },
    ignore: async () => {
      if (!(await confirmDialog("Ignore this file?", "Nothing more from it is imported, and its entries stop counting as duplicates of other files. What was imported stays.", "Ignore", "btn-primary"))) return;
      const next = afterThis(key, waitingKeys());
      const done = await during("Ignoring", async () => {
        for (const d of live()) ok(await api.ignoreStatement(d.statement.id));
        return true;
      });
      if (done) await onward(next);
    },
    delete: async () => {
      if (!(await confirmDialog("Delete this file's statements?", "Imported transactions are kept. Add the file again to read it anew."))) return;
      const next = afterThis(key, waitingKeys());
      const done = await during("Deleting", async () => {
        ok(await api.deleteStatements((details ?? []).map((d) => d.statement.id)));
        return true;
      });
      if (done) await onward(next);
    },
  };

  view.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-action]");
    const action = target?.dataset.action;
    if (!target || !action || (target as HTMLButtonElement).disabled) return;
    if (!busy || ["step", "open-file", "reveal-file"].includes(action)) void act[action]?.(target.dataset, target);
  });

  view.addEventListener("input", (event) => {
    const e = event.target as HTMLInputElement;
    const d = e.dataset;
    if (d.categoryFor) edits[d.categoryFor] = { ...edits[d.categoryFor], category: e.value };
    else if (d.entry && pane.kind === "entry") {
      pane.draft[d.entry as keyof EntryDraft] = e.value;
      const cashSlot = slot("doc").querySelector("[data-slot='entry-cash']");
      if (cashSlot) cashSlot.innerHTML = entryCash(pane);
    } else if (e.hasAttribute("data-json-text") && pane.kind === "json") pane.text = e.value;
  });

  view.addEventListener("change", (event) => {
    const e = event.target as HTMLInputElement;
    const d = e.dataset;
    if (d.typeFor) edits[d.typeFor] = { ...edits[d.typeFor], type: e.value };
    else if (d.counterpartFor) edits[d.counterpartFor] = { ...edits[d.counterpartFor], counterpart: e.value };
    else if (d.categoryFor || d.entry !== undefined || e.hasAttribute("data-json-text")) return;
    else if (e.hasAttribute("data-choose-reading") && pane.kind === "compare") {
      const s = pane.s;
      s.chosen = Number(e.value);
      s.cmp = compare([s.final, s.readings[s.chosen]]);
      return render();
    } else if (d.lineId) e.checked ? selected.add(d.lineId) : selected.delete(d.lineId);
    else if (d.group) for (const id of d.group.split(",")) e.checked ? selected.add(id) : selected.delete(id);
    else if (d.root !== undefined) {
      rootChoices = { ...rootChoices };
      for (const id of d.root.split(",")) {
        if (e.value) rootChoices[id] = e.value;
        else delete rootChoices[id];
      }
    } else return;
    render();
    schedulePreview();
  });

  void load();
  void loadAccounts().then((got) => {
    ({ accounts, roots } = got);
    if (!closed) render();
  });
  if (!waitingKeys().length) void loadFiles().then(() => !closed && render()).catch(() => {});
  return () => {
    closed = true;
    release?.();
    window.clearTimeout(timer);
    window.clearTimeout(readingsTimer);
  };
}
