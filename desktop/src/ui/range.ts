import { escapeHtml } from "../lib/dom";

/* A range of whole local days, chosen with presets or two dates. Kept in a
   list's filters as one string: "30", "84", "365", "all" or
   "custom:2026-10-01:2026-10-31". */

/** From the first day's midnight up to, not including, the midnight after the last. */
export interface DayRange {
  from: number;
  to: number;
}

export const DEFAULT_RANGE = "30";

const PRESETS: [value: string, words: string][] = [
  ["30", "Last 30 days"],
  ["84", "Last 12 weeks"],
  ["365", "Last 12 months"],
  ["all", "All time"],
  ["custom", "Custom"],
];

export function dayStart(ms: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** `n` calendar days later at the same local time, so a DST change is no hour off. */
export function plusDays(ms: number, n: number): number {
  const d = new Date(ms);
  d.setDate(d.getDate() + n);
  return d.getTime();
}

/** How many days the range holds. */
export function dayCount(r: DayRange): number {
  let n = 0;
  for (let d = r.from; d < r.to; d = plusDays(d, 1)) n++;
  return n;
}

/** "2026-10-01" for an input, in local time. */
export function isoDay(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function fromIso(text: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!m) return null;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  // Rejects 2026-02-31, which Date would roll into March.
  return d.getMonth() === Number(m[2]) - 1 && d.getDate() === Number(m[3]) ? d.getTime() : null;
}

export function customRange(first: number, last: number): string {
  return `custom:${isoDay(first)}:${isoDay(last)}`;
}

/** Which preset is chosen, "custom" for two dates. Anything else is the default. */
export function rangePreset(value: string): string {
  if (value.startsWith("custom:")) return customDays(value) ? "custom" : DEFAULT_RANGE;
  return PRESETS.some(([v]) => v === value && v !== "custom") ? value : DEFAULT_RANGE;
}

function customDays(value: string): DayRange | null {
  const [, a = "", b = ""] = value.split(":");
  const first = fromIso(a);
  const last = fromIso(b);
  if (first === null || last === null || first > last) return null;
  return { from: first, to: plusDays(last, 1) };
}

/** The days `value` stands for. All time starts on `earliest`, the first day
 *  there is anything, or today when there is nothing. */
export function parseRange(value: string, now: number, earliest: number | null): DayRange {
  const today = dayStart(now);
  const custom = value.startsWith("custom:") ? customDays(value) : null;
  if (custom) return custom;
  const preset = rangePreset(value);
  const to = plusDays(today, 1);
  if (preset === "all") return { from: earliest === null ? today : Math.min(dayStart(earliest), today), to };
  return { from: plusDays(today, 1 - Number(preset)), to };
}

const shortDay = (ms: number): string =>
  new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", ...(new Date(ms).getFullYear() === new Date().getFullYear() ? {} : { year: "numeric" }) });

/** "12 Nov – today, 30 days". */
export function rangeWords(r: DayRange, now: number): string {
  const last = plusDays(r.to, -1);
  const n = dayCount(r);
  return `${shortDay(r.from)} – ${last === dayStart(now) ? "today" : shortDay(last)}, ${n.toLocaleString()} ${n === 1 ? "day" : "days"}`;
}

/** The presets side by side, the two dates when Custom is chosen, and what the range is. */
export function rangeHtml(value: string, r: DayRange, now: number): string {
  const chosen = rangePreset(value);
  const last = plusDays(r.to, -1);
  const today = isoDay(now);
  return `<div class="ui-range">
    <div class="ui-switch" role="group" aria-label="Range">${PRESETS.map(([v, words]) => `<button type="button" data-range="${v}" aria-pressed="${v === chosen}">${escapeHtml(words)}</button>`).join("")}</div>
    ${
      chosen === "custom"
        ? `<label class="ui-note">From <input class="ui-field" type="date" data-range-from value="${isoDay(r.from)}" max="${today}" /></label>
           <label class="ui-note">to <input class="ui-field" type="date" data-range-to value="${isoDay(last)}" max="${today}" /></label>`
        : ""
    }
    <span class="ui-note">${escapeHtml(rangeWords(r, now))}</span>
  </div>`;
}

/** Turns clicks and date changes inside `element` into a new range value.
 *  Custom starts from the days shown; a first day after the last moves the last. */
export function wireRange(element: HTMLElement, current: () => DayRange, set: (value: string) => void): () => void {
  const click = (event: Event): void => {
    const v = (event.target as HTMLElement).closest<HTMLElement>("[data-range]")?.dataset.range;
    if (!v) return;
    const r = current();
    set(v === "custom" ? customRange(r.from, plusDays(r.to, -1)) : v);
  };
  const change = (event: Event): void => {
    const input = event.target as HTMLInputElement;
    if (!input.matches("[data-range-from], [data-range-to]")) return;
    const from = fromIso(element.querySelector<HTMLInputElement>("[data-range-from]")?.value ?? "");
    const to = fromIso(element.querySelector<HTMLInputElement>("[data-range-to]")?.value ?? "");
    if (from === null || to === null) return;
    if (from > to) set(input.matches("[data-range-from]") ? customRange(from, from) : customRange(to, to));
    else set(customRange(from, to));
  };
  element.addEventListener("click", click);
  element.addEventListener("change", change);
  return () => {
    element.removeEventListener("click", click);
    element.removeEventListener("change", change);
  };
}
