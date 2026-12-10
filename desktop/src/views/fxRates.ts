import { api, isEnvelopeFailure, type FxRate } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { signed } from "../lib/money";
import { datedLine, type DrawnChart } from "../ui/chart";
import { mountListPage } from "../ui/listPage";
import { listState } from "../ui/listState";

/* Exchange rates: one currency at a time (canvas Round 12 A). What it is worth
   now and how it moved, a chart, then every rate in pages, newest first. Rates
   come only from the server's ECB fetch (server/src/fx.rs), so none are added here. */

const DAY_MS = 86_400_000;
const RANGES = [
  ["30d", "30 days", 30],
  ["1y", "12 months", 365],
  ["all", "All", null],
] as const;
type Range = (typeof RANGES)[number][0];

export interface Rate extends FxRate {
  /** Noon of its day, local time. */
  day: number;
  /** Against the rate before it, in percent; null for the oldest. */
  change: number | null;
}

// Kept while the app is open.
let chosen: string | null = null;
let range: Range = "1y";
// What the last load found.
let codes: string[] = [];
let base = "EUR";
/** The currency and base the columns were named for. */
let named = "";
/** Names the columns again once a load finds another currency or base. */
let rename: () => void = () => {};

const dayOf = (iso: string): number => new Date(`${iso}T12:00:00`).getTime();
const dayText = (ms: number): string => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });

/** A rate as people read one: five figures, "0.85712", "162.35". */
export function rateText(n: number): string {
  return Number.isFinite(n) && n > 0 ? n.toLocaleString(undefined, { minimumSignificantDigits: 5, maximumSignificantDigits: 5 }) : "–";
}

export function percentText(n: number): string {
  return `${signed(n, (x) => Math.abs(x).toLocaleString(undefined, { minimumFractionDigits: 1, maximumFractionDigits: 1 }))}%`;
}

/** Newest first, each with its change from the one before it. */
export function withChanges(items: FxRate[]): Rate[] {
  const rows = [...items].sort((a, b) => b.rateDate.localeCompare(a.rateDate));
  return rows.map((r, i) => {
    const before = rows[i + 1];
    return { ...r, day: dayOf(r.rateDate), change: before ? (r.rateToBase / before.rateToBase - 1) * 100 : null };
  });
}

/** The latest rate on or before `day`, from rows newest first. */
export function rateOn(rows: Rate[], day: number): Rate | null {
  return rows.find((r) => r.day <= day) ?? null;
}

async function loadRates(): Promise<Rate[]> {
  const listed = await api.listFxRateCodes();
  const failure = isEnvelopeFailure(listed);
  if (failure || !listed.data) throw new Error(failure ?? "no answer");
  base = listed.data.base;
  codes = listed.data.codes.map((c) => c.code);
  if (!chosen || !codes.includes(chosen)) chosen = codes[0] ?? null;
  if (`${chosen}|${base}` !== named) queueMicrotask(rename);
  if (!chosen) return [];
  const items: FxRate[] = [];
  for (;;) {
    const res = await api.listFxRates({ code: chosen, limit: 500, offset: items.length });
    const wrong = isEnvelopeFailure(res);
    if (wrong || !res.data) throw new Error(wrong ?? "no answer");
    items.push(...res.data.items);
    if (!res.data.hasMore) break;
  }
  return withChanges(items);
}

function switchHtml(label: string, data: string, options: [string, string][], on: string): string {
  return `<div class="money-switch" role="group" aria-label="${label}">${options.map(([key, words]) => `<button type="button" data-${data}="${escapeHtml(key)}" aria-pressed="${key === on}">${escapeHtml(words)}</button>`).join("")}</div>`;
}

function aboveHtml(rows: Rate[]): string {
  const code = chosen ?? "";
  const pick = codes.length > 1 ? switchHtml("Currency", "code", codes.map((c) => [c, c]), code) : "";
  const now = rows[0];
  if (!now) return pick ? `<div class="money-above">${pick}</div>` : "";
  const change = (days: number): string => {
    const then = rateOn(rows, now.day - days * DAY_MS);
    return then && then !== now ? percentText((now.rateToBase / then.rateToBase - 1) * 100) : "–";
  };
  const oldest = rows[rows.length - 1];
  return `<div class="money-above">${pick}
    <div class="money-figures">
      <div><small>1 ${escapeHtml(code)} on ${escapeHtml(dayText(now.day))}</small><p><strong>${rateText(now.rateToBase)}</strong> <span class="ui-note">${escapeHtml(base)}</span></p></div>
      <div><small>1 ${escapeHtml(base)}</small><p><b>${rateText(1 / now.rateToBase)}</b> <span class="ui-note">${escapeHtml(code)}</span></p></div>
      <div><small>In 30 days</small><b>${change(30)}</b></div>
      <div><small>In 12 months</small><b>${change(365)}</b></div>
    </div>
    <div class="money-chart-head">
      ${switchHtml("Period", "range", RANGES.map(([key, words]) => [key, words]), range)}
      <small class="ui-note" data-slot="span"></small>
    </div>
    <div class="ui-chart money-line"><canvas role="img" aria-label="1 ${escapeHtml(code)} in ${escapeHtml(base)} over time"></canvas></div>
    <p class="ui-note">The server fetches the ECB's rate for every currency a transaction, statement or price uses, back to the oldest one: ${escapeHtml(code)} since ${escapeHtml(dayText(oldest.day))}.</p></div>`;
}

function mountAbove(element: HTMLElement, rows: Rate[], again: () => void): () => void {
  const canvas = element.querySelector("canvas");
  let chart: DrawnChart | null = null;
  const draw = (): void => {
    chart?.destroy();
    chart = null;
    if (!canvas || !rows.length) return;
    const to = Date.now();
    const days = RANGES.find(([key]) => key === range)![2];
    const from = days === null ? rows[rows.length - 1].day : to - days * DAY_MS;
    const shown = rows.filter((r) => r.day >= from).reverse();
    const span = element.querySelector<HTMLElement>("[data-slot='span']");
    if (span) span.textContent = shown.length ? `Low ${rateText(Math.min(...shown.map((r) => r.rateToBase)))} · high ${rateText(Math.max(...shown.map((r) => r.rateToBase)))}` : "No rates in this period";
    chart = datedLine(canvas, {
      points: shown.map((r) => ({ date: r.day, value: r.rateToBase, words: `${rateText(r.rateToBase)} ${base}` })),
      from,
      to,
      format: (v) => v.toLocaleString(undefined, { maximumFractionDigits: 3 }),
      dots: false,
    });
  };
  const click = (event: Event): void => {
    const target = event.target as HTMLElement;
    const code = target.closest<HTMLElement>("[data-code]")?.dataset.code;
    const to = target.closest<HTMLElement>("[data-range]")?.dataset.range as Range | undefined;
    if (code && code !== chosen) {
      chosen = code;
      again();
    } else if (to) {
      range = to;
      for (const b of element.querySelectorAll<HTMLElement>("[data-range]")) b.setAttribute("aria-pressed", String(b.dataset.range === to));
      draw();
    }
  };
  element.addEventListener("click", click);
  draw();
  return () => {
    element.removeEventListener("click", click);
    chart?.destroy();
  };
}

export function mount(root: HTMLElement): () => void {
  let dispose = (): void => {};
  const show = (): void => {
    dispose();
    named = `${chosen}|${base}`;
    rename = show;
    dispose = mountListPage<Rate>(root, {
      view: "fxRates",
      title: "Exchange rates",
      noun: ["rate", "rates"],
      id: (r) => `${r.code}@${r.rateDate}`,
      load: loadRates,
      above: { html: aboveHtml, mount: (element, rows) => mountAbove(element, rows, again) },
      text: () => "",
      search: false,
      opens: false,
      columns: [
        { title: "Date", sort: (r) => r.rateDate, cell: (r) => escapeHtml(dayText(r.day)) },
        { title: `1 ${chosen ?? "unit"} in ${base}`, number: true, sort: (r) => r.rateToBase, cell: (r) => rateText(r.rateToBase) },
        { title: `1 ${base} in ${chosen ?? "unit"}`, number: true, hide: "narrow", sort: (r) => 1 / r.rateToBase, cell: (r) => `<span class="ui-note">${rateText(1 / r.rateToBase)}</span>` },
        { title: "From the rate before", number: true, hide: "medium", sort: (r) => r.change, cell: (r) => `<span class="ui-note">${r.change === null ? "–" : percentText(r.change)}</span>` },
      ],
      countNote: (rows) => (rows.length ? `newest first, since ${dayText(rows[rows.length - 1].day)}` : ""),
      empty: { title: "No exchange rates yet", how: "The server fetches them from the ECB for each currency your transactions, statements and prices use." },
      create: null,
      note: "Fetched by the server",
    });
  };
  const again = (): void => {
    // The rows on hand are another currency's: none until the new ones load.
    listState("fxRates").rows = null;
    listState("fxRates").page = 0;
    show();
  };
  show();
  return () => {
    rename = () => {};
    dispose();
  };
}
