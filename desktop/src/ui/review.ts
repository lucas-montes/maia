import "../styles/review.css";
import { escapeHtml } from "../lib/dom";
import { button, path, type ButtonSpec } from "./parts";

/* What Receipts and Statements share: work that goes through steps, some done by
   the app and some left to the user. A list shows how far each one got; its page
   shows what is decided and what is left. */

/** done; left: needs the user; busy: the server is on it; failed; todo: later. */
export type StepState = "done" | "left" | "busy" | "failed" | "todo";

const SAYS: Record<StepState, string> = { done: "done", left: "needs you", busy: "in progress", failed: "failed", todo: "not yet" };

export interface Step {
  state: StepState;
  title: string;
  /** What was decided, or what is left. */
  detail: string;
}

/** The steps across the top of a page. */
export function stepsHtml(steps: Step[]): string {
  return `<ol class="rv-steps">${steps
    .map((s) => `<li class="is-${s.state}"><i role="img" aria-label="${SAYS[s.state]}"></i><span>${escapeHtml(s.title)}</span><small title="${escapeHtml(s.detail)}">${escapeHtml(s.detail)}</small></li>`)
    .join("")}</ol>`;
}

/** The same steps as dots in a list's row. */
export function progressHtml(names: readonly string[], states: StepState[]): string {
  const says = states.map((s, i) => `${names[i]}: ${SAYS[s]}`).join(", ");
  return `<span class="rv-progress" role="img" aria-label="${escapeHtml(says)}" title="${escapeHtml(says)}">${states
    .map((s, i) => `${i ? `<b class="${states[i - 1] === "done" && s !== "todo" ? "is-done" : ""}"></b>` : ""}<i class="is-${s}"></i>`)
    .join("")}</span>`;
}

/** How far a row got: the last step done, from 0; -1 when none is. A step left
 *  open before it, as a receipt confirmed without its transaction, does not count. */
export function reached(states: StepState[]): number {
  return states.lastIndexOf("done");
}

/** The names above the dots. */
export function progressHead(names: readonly string[]): string {
  return `<span class="rv-progress-head">${names.map((n) => `<span>${escapeHtml(n)}</span>`).join("")}</span>`;
}

/** A few ways to look at the same thing, one at a time. */
export function switchHtml(action: string, options: [value: string, words: string][], chosen: string, label: string): string {
  return `<div class="rv-switch" role="group" aria-label="${escapeHtml(label)}">${options
    .map(([v, words]) => `<button type="button" data-action="${action}" data-value="${escapeHtml(v)}" aria-pressed="${v === chosen}">${escapeHtml(words)}</button>`)
    .join("")}</div>`;
}

export interface ReviewHead {
  list: string;
  href: string;
  title: string;
  /** "2 of 5 that need you" */
  place: string;
  previous: string | null;
  next: string | null;
  /** The one that finishes this item, and others that replace it. */
  main: ButtonSpec[];
  /** HTML at the left of the second row: the switch. */
  view: string;
  actions: ButtonSpec[];
}

/** Every button of the page that is not about one row, always in this place. */
export function headHtml(h: ReviewHead): string {
  const step = (label: string, to: string | null): string => button({ label, action: "step", disabled: to === null, data: { to: to ?? "" } });
  return `
    <div class="rv-bar">${path(h.list, h.href, h.title)}<span class="rv-space"></span><small>${escapeHtml(h.place)}</small>${step("Previous", h.previous)}${step("Next", h.next)}${h.main.map(button).join("")}</div>
    <div class="rv-bar rv-tools">${h.view}<span class="rv-space"></span>${h.actions.map(button).join("")}</div>`;
}

// ---- Raw data ----

/** `value` as indented JSON, colored, with the entry `marked` of the list under
 *  `key` standing out. */
export function jsonHtml(value: unknown, key = "", marked: number | null = null): string {
  const color = (line: string): string =>
    escapeHtml(line).replace(/^(\s*)(&quot;.*?&quot;)(: )?/, (_, space: string, word: string, colon?: string) => (colon ? `${space}<i>${word}</i>${colon}` : `${space}${word}`));
  const lines = JSON.stringify(value, null, 2)?.split("\n") ?? [];
  let inList = false;
  let entry = -1;
  return lines
    .map((line) => {
      if (line === `  "${key}": [`) inList = true;
      else if (inList && /^ {2}\]/.test(line)) inList = false;
      else if (inList && /^ {4}\S/.test(line) && !/^ {4}[}\]]/.test(line)) entry += 1;
      const mark = inList && entry === marked && /^ {4}/.test(line);
      return mark ? `<mark>${color(line)}</mark>` : `<span>${color(line)}</span>`;
    })
    .join("");
}

// ---- Where the user is ----

/** Previous and Next go through what still needs the user, as long as this item
 *  does; otherwise through the list as it was last shown. */
export function placeIn(id: string, waiting: string[], listed: string[]): { place: string; previous: string | null; next: string | null } {
  const inQueue = waiting.includes(id);
  const order = inQueue ? waiting : listed;
  const i = order.indexOf(id);
  return {
    place: inQueue ? `${i + 1} of ${waiting.length} that need${waiting.length === 1 ? "s" : ""} you` : "",
    previous: i > 0 ? order[i - 1] : null,
    next: i >= 0 && i < order.length - 1 ? order[i + 1] : null,
  };
}

/** Where to go once `id` is dealt with: the next one waiting, then any before it. */
export function afterThis(id: string, waiting: string[]): string | null {
  const i = waiting.indexOf(id);
  return waiting[i + 1] ?? waiting.find((x) => x !== id) ?? null;
}

/** What the user last chose to look at, for this kind of page. */
export function rememberedView(name: string, options: string[], fallback: string): string {
  const saved = localStorage.getItem(`maia.${name}.view`);
  return saved && options.includes(saved) ? saved : fallback;
}

export function rememberView(name: string, value: string): void {
  localStorage.setItem(`maia.${name}.view`, value);
}
