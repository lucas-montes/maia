import { escapeHtml } from "../../lib/dom";
import { cell, chosenSum, compare, describe, droppedLines, type Column, type Comparison, type Group } from "../../lib/receiptCompare";
import { button } from "../../ui/parts";
import { jsonHtml } from "../../ui/review";
import { money } from "./list";

/* The final reading beside one model's reading: what differs, a value taken
   across with ←, a field typed into the final, or the final edited as JSON. */

export interface CompareState {
  tab: "fields" | "json";
  /** The final as stored when the view opened: what a save is checked against. */
  base: string;
  final: Column;
  /** Every model reading there is, newest first. */
  readings: Column[];
  /** Which of `readings` is beside the final; -1 when there is none. */
  chosen: number;
  cmp: Comparison;
  /** Values typed into the final, by field key. */
  typed: Record<string, string>;
  /** The final as JSON text, as typed in the JSON tab. */
  text: string;
  /** The text when the JSON tab was opened: typing since is an edit. */
  jsonAt: string;
  showSame: boolean;
}

export function startCompare(base: string, final: Column, readings: Column[], tab: "fields" | "json"): CompareState {
  const chosen = readings.length ? 0 : -1;
  return {
    tab,
    base,
    final,
    readings,
    chosen,
    cmp: compare(chosen < 0 ? [final] : [final, readings[chosen]]),
    typed: {},
    text: JSON.stringify(final.raw, null, 2),
    jsonAt: JSON.stringify(final.raw, null, 2),
    showSame: false,
  };
}

/** Puts another model reading beside the final; what was taken across goes. */
export function chooseReading(s: CompareState, i: number): void {
  s.chosen = i;
  s.cmp = compare([s.final, s.readings[i]]);
}

/** Whether a save would change anything. */
export function compareChanged(s: CompareState): boolean {
  if (s.tab === "json") return s.text !== JSON.stringify(s.final.raw, null, 2);
  return fieldsChanged(s);
}

function fieldsChanged(s: CompareState): boolean {
  const typed = Object.entries(s.typed).some(([k, v]) => v !== (s.cmp.fields.find((f) => f.key === k)?.values[0] ?? ""));
  const taken = s.cmp.fields.some((f) => f.pick !== 0) || (["items", "vat", "discounts"] as Group[]).some((g) => s.cmp[g].some((r) => r.pick !== (r.cells[0] === null ? null : 0)));
  return typed || taken;
}

const take = (label: string, data: Record<string, string>, on: boolean): string =>
  `<button type="button" class="rv-take" data-action="take" ${Object.entries(data)
    .map(([k, v]) => `data-${k}="${escapeHtml(v)}"`)
    .join(" ")} aria-pressed="${on}" title="${escapeHtml(label)}" aria-label="${escapeHtml(label)}">←</button>`;

function fieldsHtml(s: CompareState): string {
  const { cmp } = s;
  const rows = cmp.fields
    .filter((f) => s.showSame || !f.same || f.key in s.typed)
    .map((f) => {
      const finalValue = f.key in s.typed ? s.typed[f.key] : f.pick === 0 ? (f.values[0] ?? "") : (f.values[f.pick] ?? "");
      const mine = `<input class="ui-field" data-type-field="${escapeHtml(f.key)}" value="${escapeHtml(finalValue)}" placeholder="not read" aria-label="Final ${escapeHtml(f.label)}" />`;
      const theirs = f.values[1] ?? null;
      return `<tr class="${f.same ? "" : "rv-differs"}"><th>${escapeHtml(f.label)}</th><td>${mine}</td><td>${s.chosen < 0 || f.same ? "" : take(`Use “${theirs ?? "nothing"}”`, { field: f.key }, f.pick === 1 && !(f.key in s.typed))}</td><td class="${theirs === null ? "rv-quiet" : ""}">${escapeHtml(theirs ?? "not read")}</td></tr>`;
    })
    .join("");
  const group = (g: Group, title: string): string =>
    cmp[g]
      .map((row, i) => ({ row, i }))
      .filter(({ row }) => s.showSame || !row.same)
      .map(({ row, i }) => {
        const kept = row.pick === null ? undefined : cell(cmp, g, row, row.pick);
        const theirs = s.chosen < 0 ? undefined : cell(cmp, g, row, 1);
        const label = theirs ? `Use ${describe(g, theirs)}` : "Leave this out, as the model did";
        const taken = row.pick === 1 || (row.pick === null && row.cells[0] !== null);
        return `<tr class="${row.same ? "" : "rv-differs"}"><th>${escapeHtml(title)} ${i + 1}</th><td class="${kept ? "" : "rv-quiet"}">${kept ? escapeHtml(describe(g, kept)) : "left out"}${taken ? ` ${button({ label: "Keep mine", action: "untake", data: { group: g, row: String(i) } })}` : ""}</td><td>${row.same || s.chosen < 0 ? "" : take(label, { group: g, row: String(i) }, taken)}</td><td class="${theirs ? "" : "rv-quiet"}">${theirs ? escapeHtml(describe(g, theirs)) : "none"}</td></tr>`;
      })
      .join("");
  const body = rows + group("items", "Line") + group("vat", "VAT") + group("discounts", "Discount");
  const differ = cmp.fields.filter((f) => !f.same).length + (["items", "vat", "discounts"] as Group[]).reduce((n, g) => n + cmp[g].filter((r) => !r.same).length, 0);
  const sum = chosenSum(cmp);
  const lost = droppedLines(cmp).length;
  return `<table class="rv-lines rv-merge">
      <thead><tr><th>${differ} differ</th><th>Final <small>what matching uses</small></th><th></th><th>${readingChoice(s)}</th></tr></thead>
      <tbody>${body || `<tr><td colspan="4" class="rv-quiet">The final and this reading say the same.</td></tr>`}</tbody>
    </table>
    <div class="ui-actions">${button({ label: s.showSame ? "Only what differs" : "Show everything", action: "show-same" })}</div>
    <p class="rv-sum">${sum.total === null ? "No total kept" : sum.agree ? `<span class="ui-state-done">The final adds up: the lines make ${money(sum.lines)}</span>` : `<span class="ui-state-waiting">The lines make ${money(sum.lines)}, the total is ${money(sum.total)}</span>`}${lost ? `<br><small>${lost} line${lost === 1 ? "" : "s"} left out; a matched one loses its ingredient.</small>` : ""}</p>`;
}

function readingChoice(s: CompareState): string {
  if (s.chosen < 0) return `<span class="rv-quiet">No model reading is stored for it</span>`;
  return `<select class="ui-field" data-choose-reading aria-label="Model reading">${s.readings.map((r, i) => `<option value="${i}"${i === s.chosen ? " selected" : ""}>${escapeHtml(`${r.label} · ${r.note}`)}</option>`).join("")}</select>`;
}

function jsonTab(s: CompareState): string {
  const theirs = s.chosen < 0 ? `<p class="rv-quiet">No model reading is stored for it.</p>` : `<pre class="rv-json">${jsonHtml(s.readings[s.chosen].raw)}</pre>`;
  return `<div class="rv-json-edit">
      <section><h2>Final <small>editable</small></h2><textarea class="ui-field rv-json-text" data-json-text spellcheck="false" aria-label="Final JSON">${escapeHtml(s.text)}</textarea></section>
      <section><h2>${readingChoice(s)}</h2>${theirs}</section>
    </div>
    <p class="ui-note">Saving checks the JSON against the receipt's schema and says which field is wrong. Each line stays on the line it was, so its ingredient stays matched.</p>`;
}

/** The view, under the page's head. */
export function compareHtml(s: CompareState): string {
  const tab = (key: CompareState["tab"], words: string): string => `<button type="button" data-action="compare-tab" data-value="${key}" aria-pressed="${s.tab === key}">${words}</button>`;
  return `<div class="rv-compare-head"><h2>Final JSON and the model readings</h2><div class="rv-switch" role="group" aria-label="View">${tab("fields", "Fields")}${tab("json", "JSON")}</div></div>
    ${s.tab === "fields" ? fieldsHtml(s) : jsonTab(s)}
    <p class="ui-note">Type into the final, or take a value across with ←. Model readings never change, so you can always go back to one.</p>`;
}
