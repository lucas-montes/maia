import "../../styles/statements.css";
import { formatAddress, goTo } from "../../lib/address";
import { api, type FinanceAccountRoot, type ImportPreview, type PreviewAccount, type StatementDetail, type StatementImportBatchEntry, type StatementImportLine, type StatementLine, type TransferMatch } from "../../lib/api";
import { el, escapeHtml } from "../../lib/dom";
import { confirmDialog, toast } from "../../lib/overlay";
import { isUnbookableTrade, liveMatches, reviewEmptiness, localMatchSide, matchedLineIds, selectableLineIds, tradeLabel, tradeOf } from "../../lib/statementReview";
import { accountGroups, basename, fileSteps, periodOf } from "../../lib/statementSteps";
import { listState } from "../../ui/listState";
import { button, emptyList, errorText, notice, path, problem, type ButtonSpec } from "../../ui/parts";
import { pickOne } from "../../ui/picker";
import { openMenu } from "../../ui/menu";
import { strategyMenu } from "../../lib/aiSetup";
import { afterThis, headHtml, jsonHtml, placeIn, rememberedView, rememberView, stepsHtml, switchHtml } from "../../ui/review";
import type { StatementReadings } from "../../lib/api";
import { cash, cell, columnsOf, compare, describe as rowWords, merged, pickColumn, wholeColumn, type Comparison } from "../../lib/statementCompare";
import { readingNote } from "../../lib/receiptPage";
import { loadAccounts, loadFile, loadFiles, waitingKeys, type Account } from "./data";

const VIEWS: [string, string][] = [["entries", "Entries"], ["json", "Raw JSON"], ["both", "Both"]];
const PREVIEW_MS = 250;

interface Edit {
  type?: string;
  category?: string;
  counterpart?: string;
}

function money(amount: number, currency: string): string {
  const n = Math.abs(amount).toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return `${amount < 0 ? "−" : ""}${n} ${currency}`;
}

const day = (ms: number): string => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short" });
const month = (ms: number): string => new Date(ms).toLocaleDateString(undefined, { month: "long", year: "numeric" });

/** One dropped file: every account it holds, every entry, in one table, and what
 *  importing the ticked entries would do. The server decides; the numbers are
 *  its own (`POST /statements/preview`, the import run and rolled back). */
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
  let look = rememberedView("statement", VIEWS.map(([v]) => v), "entries");
  /** The PDF's readings, side by side, while that view is open. */
  let readings: { statementId: string; data: StatementReadings; cmp: Comparison } | null = null;
  let readingsTimer = 0;

  const view = el(`
    <div class="rv-page st-page">
      <header data-slot="head"></header>
      <div data-slot="steps"></div>
      <div class="rv-notes" data-slot="notes" aria-live="polite"></div>
      <div class="rv-body" data-slot="body">
        <aside class="rv-source" aria-label="What was read"><pre class="rv-json" data-slot="json"></pre></aside>
        <div class="rv-doc" data-slot="doc"></div>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;

  const live = (): StatementDetail[] => (details ?? []).filter((d) => d.statement.status !== "ignored");
  const selectable = (): Set<string> => selectableLineIds(live());
  const ticked = (): string[] => [...selected].filter((id) => selectable().has(id));

  // ---- Drawing ----

  const render = (): void => {
    if (!details) return;
    const focus = focusMark();
    slot("head").innerHTML = head();
    slot("steps").innerHTML = stepsHtml(fileSteps(details, preview, selected));
    renderNotes();
    const body = slot("body");
    body.dataset.look = look;
    (view.querySelector(".rv-source") as HTMLElement).hidden = look === "entries";
    slot("doc").hidden = look === "json";
    if (look !== "entries" && !slot("json").childElementCount) slot("json").innerHTML = jsonHtml({ statements: details.map((d) => ({ ...d.statement, lines: d.lines, matches: d.matches })) });
    const doc = slot("doc");
    const top = doc.scrollTop;
    doc.innerHTML = readings ? readingsHtml(readings.data, readings.cmp) : tableHtml();
    doc.scrollTop = top;
    doc.querySelectorAll<HTMLInputElement>("[data-some]").forEach((box) => (box.indeterminate = true));
    restore(focus);
  };

  const renderNotes = (): void => {
    const warnings = (details ?? []).flatMap((d) => d.statement.warnings);
    slot("notes").innerHTML = [
      failure ? problem(failure) : "",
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

  const head = (): string => {
    const { place, previous, next } = placeIn(key, waitingKeys(), listState("statements").order);
    const n = ticked().length;
    const making = preview?.totals.transactions ?? n;
    const ignored = !live().length;
    const waiting = waitingKeys();
    const onward = waiting.includes(key) && afterThis(key, waiting) !== null;
    // Nothing to book when every ticked entry is blocked: importing would only fail again.
    const main: ButtonSpec[] = readings
      ? [{ label: "Back to entries", action: "readings" }, { label: "Stage this", kind: "main", action: "stage-reading", disabled: !!busy || readings.data.reading || !readings.cmp.columns.length }]
      : ignored || !selectable().size
        ? []
        : [{ label: `Import ${making}${onward ? " and next" : ""}`, kind: "main", action: "import", disabled: !n || making === 0 || !!busy || previewing }];
    const first = details?.[0]?.statement;
    return headHtml({
      list: "Statements",
      href: formatAddress({ view: "statements", item: null }),
      title: key.startsWith("~") && first ? `${first.institution}, ${first.accountName}` : basename(key),
      place,
      previous,
      next,
      main,
      view: switchHtml("look", VIEWS, look, "What to show"),
      actions: [
        ...(selectable().size
          ? [
              { label: "Tick all", action: "tick-all", disabled: n === selectable().size },
              { label: "Untick all", action: "untick-all", disabled: !n },
              { label: "Skip ticked", action: "skip", disabled: !n },
            ]
          : []),
        ...(pdfStatement() ? [{ label: "Readings", action: "readings", ...(readings ? { data: { on: "true" } } : {}) }] : []),
        ...(ignored ? [] : [{ label: "Ignore file", action: "ignore" }]),
        { label: "Delete", kind: "danger" as const, action: "delete" },
      ],
    });
  };

  // ---- The table ----

  const blockedBy = (id: string): string => preview?.errors.find((e) => e.lineId === id)?.error ?? "";

  const typeCell = (line: StatementLine, can: boolean): string => {
    const trade = tradeOf(line);
    if (trade) return `<span class="rv-quiet">Trade</span>`;
    if (!can) return "";
    const type = edits[line.id]?.type ?? line.suggestedType ?? (line.amount < 0 ? "expense" : "income");
    return `<select class="ui-field" data-type-for="${escapeHtml(line.id)}" aria-label="Type of ${escapeHtml(line.description)}">${["expense", "income", "transfer"].map((t) => `<option${t === type ? " selected" : ""}>${t}</option>`).join("")}</select>`;
  };

  const categoryCell = (line: StatementLine, can: boolean): string => {
    const trade = tradeOf(line);
    if (trade) return `<span class="rv-quiet">${trade.side === "buy" ? "Cash to securities" : "Securities to cash"}</span>`;
    if (!can) return escapeHtml(line.suggestedCategory ?? "");
    const value = edits[line.id]?.category ?? line.suggestedCategory ?? "";
    return `<input class="ui-field" data-category-for="${escapeHtml(line.id)}" value="${escapeHtml(value)}" placeholder="Category" aria-label="Category of ${escapeHtml(line.description)}" />`;
  };

  const statusCell = (line: StatementLine, blocked: string): string => {
    if (blocked || line.status === "error") return `<span class="ui-state-failed">Cannot import</span>`;
    const words: Record<string, string> = { imported: "Imported", skipped: "Skipped", duplicate: "In another file", informational: "Nothing to book", pending: "" };
    return `<span class="${line.status === "imported" ? "ui-state-done" : "rv-quiet"}"${line.duplicateOf ? ` title="The same entry is in another file"` : ""}>${escapeHtml(words[line.status] ?? line.status)}</span>`;
  };

  const check = (id: string, label: string): string =>
    `<input type="checkbox" class="ui-check" data-line-id="${escapeHtml(id)}" aria-label="Import ${escapeHtml(label)}"${selected.has(id) ? " checked" : ""} />`;

  const why = (line: StatementLine, blocked: string): string => {
    const reason = blocked || line.importError || "";
    if (!reason) return "";
    const rate = /rate/i.test(reason) ? ` <a href="${formatAddress({ view: "fxRates", item: null })}">Add the rate</a>` : "";
    return `<br><small class="ui-state-failed">${escapeHtml(reason)}</small>${rate}`;
  };

  const lineHtml = (line: StatementLine, ids: Set<string>): string => {
    const can = ids.has(line.id);
    const blocked = blockedBy(line.id);
    const label = tradeLabel(tradeOf(line));
    const quiet = !can && line.status !== "error";
    return `<tr class="${blocked || line.status === "error" ? "rv-left" : quiet ? "rv-quiet" : ""}">
      <td>${can ? check(line.id, line.description) : ""}</td>
      <td class="rv-date">${escapeHtml(day(line.postedAt))}</td>
      <td>${label ? `${escapeHtml(label)}<br><small>${escapeHtml(line.description)}</small>` : escapeHtml(line.description)}${why(line, blocked)}</td>
      <td class="ui-number">${escapeHtml(money(line.amount, line.currencyCode))}</td>
      <td><div class="st-kind">${typeCell(line, can)}${categoryCell(line, can)}</div></td>
      <td class="st-now">${statusCell(line, blocked)}</td>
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
    const status = match.debit.status === "imported" || match.credit.status === "imported" ? `<span class="ui-state-done">Imported</span>` : `<span class="rv-quiet">${known ? "One transfer" : `Maybe, ${Math.round(match.confidence * 100)}%`}</span>`;
    return `<tr class="${blocked ? "rv-left" : can ? "" : "rv-quiet"}">
      <td>${can ? check(side!, match.debit.description) : ""}</td>
      <td class="rv-date">${escapeHtml(day(match.debit.postedAt))}</td>
      <td>${escapeHtml(match.debitAccountName ?? "Out")} → ${escapeHtml(match.creditAccountName ?? "In")}<br><small>${escapeHtml(match.debit.description)}${match.reason ? `. ${escapeHtml(match.reason)}` : ""}</small>${blocked ? `<br><small class="ui-state-failed">${escapeHtml(blocked)}</small>` : ""}</td>
      <td class="ui-number">${escapeHtml(money(Math.abs(match.debit.amount), match.debit.currencyCode))}</td>
      <td><div class="st-kind"><span class="rv-quiet">Transfer</span>${other}</div></td>
      <td class="st-now">${status}</td>
    </tr>`;
  };

  const accountHtml = (group: StatementDetail[], ids: Set<string>): string => {
    const s = group[0].statement;
    const statementIds = group.map((d) => d.statement.id);
    const described: PreviewAccount | undefined = preview?.accounts.find((a) => a.statementIds.some((id) => statementIds.includes(id)));
    const ignored = group.every((d) => d.statement.status === "ignored");
    const own = group.flatMap((d) => d.lines).filter((l) => ids.has(l.id));
    const all = own.length > 0 && own.every((l) => selected.has(l.id));
    const some = !all && own.some((l) => selected.has(l.id));
    const known = described ? described.resolution === "existing" : !!s.accountId;
    const name = described?.name ?? s.resolvedAccountName ?? s.accountName;
    const sourceRoot = roots.find((r) => r.source === s.source);
    const choice = statementIds.map((id) => rootChoices[id]).find(Boolean) ?? "";
    const institutions = `<select class="ui-field" data-root="${escapeHtml(statementIds.join(","))}" aria-label="Institution of ${escapeHtml(name)}"><option value="">${escapeHtml(sourceRoot?.name ?? s.institution)}${sourceRoot ? "" : " (new)"}</option>${roots
      .filter((r) => r.source === null)
      .map((r) => `<option value="${escapeHtml(r.id)}"${r.id === choice ? " selected" : ""}>${escapeHtml(r.name)}</option>`)
      .join("")}</select>`;
    const suggestions = !known && s.accountNumber ? (described?.suggestions ?? []).map((x) => button({ label: `No, it is ${x.name}`, action: "adopt", data: { account: x.id, source: s.source, number: s.accountNumber! } })) : [];
    const choose = s.accountNumber && !ignored ? [button({ label: known ? "Another account" : "Choose an account", action: "choose-account", data: { source: s.source, number: s.accountNumber } })] : [];
    const balances = s.openingBalance !== null || s.closingBalance !== null ? `${s.openingBalance === null ? "?" : money(s.openingBalance, s.currencyCode)} → ${s.closingBalance === null ? "?" : money(s.closingBalance, s.currencyCode)}` : "";
    const facts = [s.accountNumber, periodOf(group.map((d) => d.statement.periodStart), group.map((d) => d.statement.periodEnd)), balances].filter(Boolean).map((x) => escapeHtml(x!)).join(" · ");
    const resolution = ignored
      ? `<span class="rv-quiet">Ignored</span>`
      : known
        ? `<span class="rv-quiet">Goes into ${escapeHtml(name)}</span>`
        : `<span class="ui-state-waiting">New: the import creates it</span>`;
    return `<tr class="st-account${known || ignored ? "" : " rv-left"}"><td>${own.length ? `<input type="checkbox" class="ui-check" data-group="${escapeHtml(own.map((l) => l.id).join(","))}" aria-label="Import every entry of ${escapeHtml(name)}"${all ? " checked" : ""}${some ? " data-some" : ""} />` : ""}</td>
      <td colspan="5"><div class="st-account-row"><div><strong>${escapeHtml(name)}</strong> ${resolution}<br><small>${facts}</small></div><span class="rv-space"></span>${suggestions.join("")}${choose.join("")}${ignored ? "" : institutions}</div></td></tr>`;
  };

  const tableHtml = (): string => {
    const all = details ?? [];
    if (all.every((d) => !d.lines.length)) {
      const broken = all.find((d) => d.statement.parseError)?.statement.parseError;
      return emptyList(broken ? "This file could not be read" : "No entries in this file", broken ?? "Drop the file again to read it anew.");
    }
    const ids = selectable();
    const local = new Set(all.flatMap((d) => d.lines.map((l) => l.id)));
    const matches = liveMatches(all);
    const matched = matchedLineIds(matches);
    const rows = accountGroups(all).map((group) => {
      const lines = group.flatMap((d) => d.lines);
      const mine = new Set(lines.map((l) => l.id));
      // A transfer is one row, under the account the money leaves (or the only one here).
      const transfers = matches.filter((m) => (mine.has(m.debitLineId) ? true : mine.has(m.creditLineId) && !local.has(m.debitLineId)));
      const entries: { at: number; html: string }[] = [
        ...lines.filter((l) => !matched.has(l.id)).map((l) => ({ at: l.postedAt, html: lineHtml(l, ids) })),
        ...transfers.map((m) => ({ at: m.debit.postedAt, html: transferHtml(m, local, ids) })),
      ].sort((a, b) => a.at - b.at);
      let shown = "";
      const months = new Set(entries.map((e) => month(e.at))).size > 1;
      const body = entries
        .map((e) => {
          const m = month(e.at);
          const heading = months && m !== shown ? `<tr class="st-month"><td></td><td colspan="5">${escapeHtml(m)}</td></tr>` : "";
          shown = m;
          return heading + e.html;
        })
        .join("");
      const none = body ? "" : `<tr class="rv-quiet"><td></td><td colspan="5"><small>Its entries are the transfers shown with the other account.</small></td></tr>`;
      return `<tbody>${accountHtml(group, ids)}${body || none}</tbody>`;
    });
    return `<table class="rv-lines st-entries"><thead><tr><th><span class="sr-only">Import</span></th><th>Date</th><th>Entry</th><th class="ui-number">Amount</th><th>Type and category</th><th class="st-now">Now</th></tr></thead>${rows.join("")}</table>
      ${all.some((d) => d.lines.some(isUnbookableTrade)) ? `<p class="ui-note">Trades with nothing to book were read before trades kept their details, or moved no cash.</p>` : ""}`;
  };

  // ---- Readings ----

  /** The statement read from a PDF, the only kind with readings. */
  const pdfStatement = (): string | null =>
    live().find((d) => d.statement.source === "firstrade" && (d.statement.parsed as { format?: string } | null)?.format === "pdf")?.statement.id ?? null;

  const usd = (n: number): string => `${n < 0 ? "−" : ""}$${Math.abs(n).toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;

  const pickCell = (label: string, picked: boolean, data: Record<string, string>): string =>
    `<button type="button" class="rv-cell" aria-pressed="${picked}"${Object.entries(data)
      .map(([k, v]) => ` data-${k}="${escapeHtml(v)}"`)
      .join("")}>${escapeHtml(label)}</button>`;

  const readingsHtml = (data: StatementReadings, cmp: Comparison): string => {
    const failed = data.readings.filter((r) => r.outcome !== "ok");
    const models = [button({ label: "Read ▾", action: "read-with", disabled: data.reading || !!busy || !data.strategies.length, hint: data.strategies.length ? "Read it again with a strategy you choose; every answer is kept." : "No strategy reads statements: add one in Settings › Models & pipelines." })];
    const intro = `<p class="rv-quiet">Each model's answer is kept. Pick a whole reading at the top of its column, or row by row; "Stage this" stages the statement again from what you picked. Entries already imported or skipped stay as they are.</p>
      <div class="ui-actions">${models.join("")}${data.reading ? `<small>${escapeHtml(readingNote(data.state, null) || "A model is reading it.")}</small>` : ""}</div>
      ${data.state === "needs_review" ? notice("<span>The reading it is staged from does not add up. Read it with another strategy, or pick rows from the readings below.</span>") : ""}
      ${data.lastError ? problem(`The last read failed: ${data.lastError}`) : ""}`;
    if (!cmp.columns.length) return `${intro}${emptyList("No reading yet", "Read it with a strategy: Read ▾ above.")}${failedHtml(failed)}`;
    const h = data.header;
    const { moved, off } = cash(cmp, h?.openingCash ?? null, h?.closingCash ?? null);
    const whole = wholeColumn(cmp);
    const head = cmp.columns
      .map((c, col) => {
        const verdict = c.checks.length ? `<small class="ui-state-waiting">${escapeHtml(c.checks.join(" · "))}</small>` : `<small class="ui-state-done">Adds up</small>`;
        return `<th>${escapeHtml(c.label)}<br><small class="rv-quiet">${escapeHtml(c.note)}</small><br>${verdict}<br>${pickCell(whole === col ? "All of this one" : "Use all of this one", whole === col, { action: "pick-column", col: String(col) })}</th>`;
      })
      .join("");
    const body = cmp.rows
      .map((row, i) => {
        const cells = cmp.columns
          .map((_, col) => {
            const r = cell(cmp, row, col);
            return `<td>${r ? pickCell(rowWords(r), row.pick === col, { action: "pick-row", row: String(i), col: String(col) }) : `<span class="rv-quiet">—</span>`}</td>`;
          })
          .join("");
        return `<tr class="${row.same ? "" : "rv-differs"}"><th>${i + 1}</th>${cells}<td>${pickCell("Leave out", row.pick === null, { action: "pick-row", row: String(i), col: "" })}</td></tr>`;
      })
      .join("");
    const sum =
      off === null
        ? `Rows kept move ${usd(moved)}.`
        : `${usd(h!.openingCash!)} ${moved < 0 ? "−" : "+"} ${usd(Math.abs(moved))} = ${usd(h!.openingCash! + moved)}, against ${usd(h!.closingCash!)} at the end: ${off === 0 ? "it adds up" : `off by ${usd(off)}`}.`;
    const answers = cmp.columns
      .map((c) => `<details><summary>${escapeHtml(c.label)}: its answer</summary><pre class="rv-json">${escapeHtml(c.rawText ?? "")}</pre></details>`)
      .join("");
    const sent = cmp.columns.find((c) => c.inputText)?.inputText;
    return `${intro}
      <section><h2>Rows</h2><table class="rv-lines rv-compare"><thead><tr><th></th>${head}<th><span class="sr-only">Leave out</span></th></tr></thead><tbody>${body}</tbody></table>
      <p class="rv-sum" aria-live="polite">${escapeHtml(sum)}</p></section>
      <section><h2>What each model returned</h2>${answers}${sent ? `<details><summary>The page text they were sent</summary><pre class="rv-json">${escapeHtml(sent)}</pre></details>` : ""}</section>
      ${failedHtml(failed)}`;
  };

  const failedHtml = (failed: StatementReadings["readings"]): string =>
    failed.length
      ? `<section><h2>Calls that gave no reading</h2><ul>${failed.map((r) => `<li><small>${escapeHtml(`${r.modelId} (${r.model}): ${r.outcome.replace(/_/g, " ")}${r.error ? `, ${r.error}` : ""}`)}</small></li>`).join("")}</ul></section>`
      : "";

  const loadReadings = async (statementId: string): Promise<void> => {
    const data = ok(await api.statementReadings(statementId));
    if (!data || closed) return;
    const columns = columnsOf(data.readings, data.current, (ms) => new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }));
    // A redraw while reading keeps the picks when the readings did not change.
    const same = readings && readings.cmp.columns.map((c) => c.id).join() === columns.map((c) => c.id).join();
    readings = { statementId, data, cmp: same ? readings!.cmp : compare(columns) };
    window.clearTimeout(readingsTimer);
    if (data.reading)
      readingsTimer = window.setTimeout(async () => {
        await loadReadings(statementId).catch(() => {});
        // Done reading: the entries may have been staged again from its answer.
        if (readings && !readings.data.reading) await load();
      }, 3000);
    render();
  };

  // ---- Focus across redraws ----

  const FOCUSABLE = ["data-line-id", "data-type-for", "data-category-for", "data-counterpart-for", "data-root", "data-group", "data-action"];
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

  const load = async (): Promise<void> => {
    try {
      const got = await loadFile(key);
      if (closed) return;
      if (!got) {
        details = null;
        slot("head").innerHTML = `<div class="rv-bar rv-tools">${path("Statements", formatAddress({ view: "statements", item: null }), "Not found")}</div>`;
        slot("steps").innerHTML = "";
        slot("doc").innerHTML = emptyList("This file has no statements any more", "It may have been deleted.");
        (view.querySelector(".rv-source") as HTMLElement).hidden = true;
        return;
      }
      details = got;
      slot("json").innerHTML = "";
      // What can be imported starts ticked: it is what the user usually wants.
      selected = selectable();
      failure = "";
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

  const act: Record<string, (d: DOMStringMap, pressed: HTMLElement) => unknown> = {
    step: (d) => d.to && goTo("statements", d.to),
    look: (d) => {
      look = d.value!;
      rememberView("statement", look);
      render();
    },
    readings: async () => {
      if (readings) {
        readings = null;
        window.clearTimeout(readingsTimer);
        return render();
      }
      const id = pdfStatement();
      if (id) await during("Loading the readings", async () => (await loadReadings(id), false));
    },
    "read-with": async (_, pressed) => {
      if (!readings) return;
      const { statementId } = readings;
      const { strategies } = readings.data;
      const id = await openMenu(pressed, strategyMenu(strategies, "reads new statements"), "Read with");
      const strategy = strategies.find((s) => s.id === id);
      if (!strategy) return;
      const sent = await during(`Sending it to ${strategy.name}`, async () => {
        ok(await api.readStatementAgain(statementId, strategy.id));
        return true;
      });
      if (sent) {
        toast(`${strategy.name} is reading it; each answer shows up here`, "ok");
        await loadReadings(statementId);
      }
    },
    "pick-row": (d) => {
      const row = readings?.cmp.rows[Number(d.row)];
      if (row) row.pick = d.col === "" ? null : Number(d.col);
      render();
    },
    "pick-column": (d) => {
      if (readings) pickColumn(readings.cmp, Number(d.col));
      render();
    },
    "stage-reading": async () => {
      if (!readings) return;
      const { statementId, cmp } = readings;
      const whole = wholeColumn(cmp);
      const choice = whole === null ? { transactions: merged(cmp) } : { readingId: cmp.columns[whole].id };
      let warnings: string[] = [];
      const done = await during("Staging it again", async () => {
        warnings = ok(await api.chooseStatementReading(statementId, choice))?.warnings ?? [];
        return true;
      });
      if (!done) return;
      toast(warnings.length ? `Staged again; ${warnings.length} thing${warnings.length === 1 ? "" : "s"} still do not add up` : "Staged again; it adds up", warnings.length ? "err" : "ok");
      readings = null;
      await loadFiles().catch(() => {});
      await load();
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
    if (!busy || ["step", "look"].includes(action)) void act[action]?.(target.dataset, target);
  });

  view.addEventListener("input", (event) => {
    const e = event.target as HTMLInputElement;
    const id = e.dataset.categoryFor;
    if (id) edits[id] = { ...edits[id], category: e.value };
  });

  view.addEventListener("change", (event) => {
    const e = event.target as HTMLInputElement;
    const d = e.dataset;
    if (d.typeFor) edits[d.typeFor] = { ...edits[d.typeFor], type: e.value };
    else if (d.counterpartFor) edits[d.counterpartFor] = { ...edits[d.counterpartFor], counterpart: e.value };
    else if (d.categoryFor) return;
    else if (d.lineId) e.checked ? selected.add(d.lineId) : selected.delete(d.lineId);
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
    window.clearTimeout(timer);
    window.clearTimeout(readingsTimer);
  };
}
