import { api } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { changeText, DAY_MS, dayDate, shortDate, weighIns, weighInAt, weightText, type WeighIn } from "../lib/training";
import { datedLine, type DrawnChart } from "../ui/chart";
import { mountListPage } from "../ui/listPage";

/* Weight: what it is now and how it went, then every weigh-in in pages of 20,
   newest first (plan desktop-ui-redesign, D15). */

const RANGES = [
  ["3m", "3 months", 91],
  ["1y", "1 year", 365],
  ["all", "All", null],
] as const;
type Range = (typeof RANGES)[number][0];

// The chosen range, kept while the app is open.
let range: Range = "1y";
let height: { cm: number; date: number } | null = null;

async function load(): Promise<WeighIn[]> {
  const res = await api.listBodyMetrics();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  const latest = res.data.find((m) => m.heightCm !== null);
  height = latest ? { cm: latest.heightCm!, date: latest.date } : null;
  return weighIns(res.data).reverse();
}

function summary(newestFirst: WeighIn[]): string {
  const list = [...newestFirst].reverse();
  const now = list[list.length - 1];
  if (!now) return height ? `<div class="weight-figures"><div><small>Height</small><b>${height.cm} cm</b></div></div>` : "";
  const month = weighInAt(list, now.date - 30 * DAY_MS);
  const top = list.reduce((a, b) => (b.average > a.average ? b : a));
  const figure = (label: string, value: string, note = ""): string => `<div><small>${escapeHtml(label)}</small><b>${escapeHtml(value)}</b>${note ? `<span class="ui-note">${escapeHtml(note)}</span>` : ""}</div>`;
  return `<div class="weight-figures">
    <div><small>Now, 7-day average</small><p><strong>${escapeHtml(weightText(now.average))}</strong> <span class="ui-note">${escapeHtml(weightText(now.kg))} on ${escapeHtml(dayDate(now.date))}</span></p></div>
    ${month ? figure("30 days", changeText(now.average - month.average)) : ""}
    ${top !== now ? figure(`Since the top, ${shortDate(top.date)}`, changeText(now.average - top.average)) : ""}
    ${height ? figure("Height", `${height.cm.toLocaleString()} cm`, `measured ${shortDate(height.date)}`) : ""}
  </div>`;
}

function rangeButtons(): string {
  return RANGES.map(([key, label]) => `<button type="button" data-range="${key}" aria-pressed="${key === range}">${label}</button>`).join("");
}

function aboveHtml(rows: WeighIn[]): string {
  if (!rows.length) return summary(rows);
  return `${summary(rows)}
    <div class="weight-chart-head">
      <div class="weight-switch" role="group" aria-label="Period">${rangeButtons()}</div>
      <small class="ui-note weight-key"><i class="weight-dot"></i>Weigh-in <i class="weight-line"></i>7-day average</small>
    </div>
    <div class="ui-chart weight-chart"><canvas role="img" aria-label="Weight: each weigh-in, and the 7-day average"></canvas></div>`;
}

function mountChart(element: HTMLElement, rows: WeighIn[]): (() => void) | void {
  const canvas = element.querySelector("canvas");
  if (!canvas) return;
  let chart: DrawnChart | null = null;
  const draw = (): void => {
    chart?.destroy();
    const list = [...rows].reverse();
    const to = Date.now();
    const days = RANGES.find(([key]) => key === range)![2];
    const from = days === null ? list[0].date : to - days * DAY_MS;
    const shown = list.filter((w) => w.date >= from);
    chart = datedLine(canvas, {
      points: shown.map((w) => ({ date: w.date, value: w.average, words: `7-day average ${weightText(w.average)}; weighed ${weightText(w.kg)}` })),
      around: shown.map((w) => ({ date: w.date, value: w.kg })),
      from,
      to,
      format: (v) => `${v.toLocaleString(undefined, { maximumFractionDigits: 1 })} kg`,
      dots: false,
    });
  };
  const pick = (event: Event): void => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-range]");
    if (!button) return;
    range = button.dataset.range as Range;
    for (const b of element.querySelectorAll<HTMLElement>("[data-range]")) b.setAttribute("aria-pressed", String(b === button));
    draw();
  };
  element.addEventListener("click", pick);
  draw();
  return () => {
    element.removeEventListener("click", pick);
    chart?.destroy();
  };
}

export function mount(root: HTMLElement): () => void {
  return mountListPage<WeighIn>(root, {
    view: "bodyMetrics",
    title: "Weight",
    noun: ["weigh-in", "weigh-ins"],
    id: (w) => w.id,
    load,
    above: { html: aboveHtml, mount: mountChart },
    text: () => "",
    search: false,
    opens: false,
    paged: true,
    columns: [
      { title: "Date", sort: (w) => w.date, cell: (w) => `<span class="ui-note">${escapeHtml(dayDate(w.date))}</span>` },
      { title: "Weight", sort: (w) => w.kg, cell: (w) => escapeHtml(weightText(w.kg)), number: true },
      { title: "Change", sort: (w) => w.change, cell: (w) => `<span class="ui-note">${w.change === null ? "" : escapeHtml(changeText(w.change))}</span>`, number: true },
      { title: "7-day average", sort: (w) => w.average, cell: (w) => escapeHtml(weightText(w.average)), number: true },
    ],
    countNote: (rows) => (rows.length ? `newest first, since ${shortDate(rows[rows.length - 1].date)}` : ""),
    empty: { title: "No weigh-ins yet", how: "Weigh-ins entered on the phone show up here after it syncs." },
    create: null,
  });
}
