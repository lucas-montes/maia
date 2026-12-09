import { formatAddress } from "../lib/address";
import { api, type DashboardCounts, type Envelope, type Nutrients, type Overview, type SyncInfo } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { dayDate, inOrder, notEstimated, spendingComparison, taskTime, usualWeek } from "../lib/overviewText";
import { addDaysMs, buildOccurrences, startOfDayMs, type CalendarOccurrence } from "../lib/recurrence";
import { pairingCode, pairingProblem } from "../lib/pairing";
import { countsAtom, syncAtom, type ViewId } from "../lib/stores";
import { sources } from "../lib/syncText";
import { hoursShown, place } from "../lib/timeline";
import { glanceBars, glanceLine, type DrawnChart } from "../ui/chart";
import { errorText, problem } from "../ui/parts";
import { openStage } from "../ui/queuePage";

const CANCELLED = 2;
const CHARTED = ["food", "volume", "energy", "spending"] as const;

const whole = (n: number): string => Math.round(n).toLocaleString();
const shortDay = (day: string): string => dayDate(day).toLocaleDateString(undefined, { day: "numeric", month: "short" });
const longDay = (day: string): string => dayDate(day).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
const link = (view: ViewId, item: string | null = null): string => escapeHtml(formatAddress({ view, item }));

interface Data {
  /** The day it was read on, so a page left open overnight starts afresh. */
  today: number;
  overview: Overview;
  tasks: CalendarOccurrence[];
  currency: string;
}

async function unwrap<T>(request: Promise<Envelope<T>>): Promise<T> {
  const res = await request;
  if (!res.success || res.data === undefined) throw new Error(res.error ?? "no answer");
  return res.data;
}

async function load(): Promise<Data> {
  const today = startOfDayMs(Date.now());
  const [overview, tasks, currency] = await Promise.all([
    unwrap(api.getOverview()),
    unwrap(api.listTasksRange({ start: today, end: addDaysMs(today, 1) - 1 })),
    unwrap(api.getBaseCurrency()),
  ]);
  const current = tasks.filter((t) => t.taskStatus !== CANCELLED);
  return { today, overview, tasks: inOrder(buildOccurrences(current, today, today)), currency };
}

/** Kept between visits, so the page is there at once. */
let last: Data | null = null;

/** Overview: the day as a timeline; beside it how syncing goes and the code to
 *  pair a phone, what is waiting for the user, and how food, training and
 *  spending are going. */
export function mount(root: HTMLElement): () => void {
  const view = el(`
    <div class="day-page">
      <section class="day" aria-label="Today" data-slot="day"></section>
      <div class="day-rest">
        <div data-slot="problem"></div>
        <section class="day-row day-sync" aria-label="Sync" data-slot="sync"></section>
        <section class="day-waiting" data-slot="waiting"></section>
        <section class="day-row" data-slot="foodRow"></section>
        <section class="day-row" data-slot="trainingRow"></section>
        <section class="day-row" data-slot="spendingRow"></section>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
  // "Check" and "Import" open the list on what needs the user, not on everything.
  slot("waiting").addEventListener("click", (event) => {
    const link = (event.target as HTMLElement).closest<HTMLElement>("[data-waiting]");
    if (!link) return;
    event.preventDefault();
    openStage(link.dataset.waiting as ViewId, "you");
  });
  let charts: DrawnChart[] = [];
  let closed = false;
  let drawn = "";

  const draw = (data: Data): void => {
    const key = JSON.stringify(data);
    if (key === drawn) return;
    drawn = key;
    charts.forEach((c) => c.destroy());
    slot("day").innerHTML = dayHtml(data.tasks, data.overview.overdue);
    slot("foodRow").innerHTML = foodHtml(data.overview.food);
    slot("trainingRow").innerHTML = trainingHtml(data.overview.training);
    slot("spendingRow").innerHTML = spendingHtml(data.overview.spending, data.currency);
    charts = CHARTED.flatMap((name) => {
      const canvas = view.querySelector<HTMLCanvasElement>(`canvas[data-chart='${name}']`);
      return canvas ? [drawChart[name](canvas, data.overview)] : [];
    });
  };

  const refresh = async (): Promise<void> => {
    try {
      last = await load();
      if (closed) return;
      slot("problem").innerHTML = "";
      draw(last);
    } catch (e) {
      if (!closed) slot("problem").innerHTML = problem(`Could not load the overview: ${errorText(e)}`);
    }
  };

  if (last && last.today === startOfDayMs(Date.now())) draw(last);
  else slot("day").innerHTML = dayHtml([], []);
  void refresh();
  // Every minute the clock moves on, and with it what comes next.
  const tick = window.setInterval(() => {
    if (last && last.today !== startOfDayMs(Date.now())) void refresh();
    else if (last) slot("day").innerHTML = dayHtml(last.tasks, last.overview.overdue);
  }, 60_000);
  let syncDrawn = "";
  const drawSync = (): void => {
    const { info } = syncAtom.get();
    if (closed) return;
    const html = syncHtml(info, info && info.isListening && !pairingProblem(info) ? pairingCode(info, drawSync) : "");
    // Read every half minute: left alone while nothing changed, so a link keeps its focus.
    if (html === syncDrawn) return;
    syncDrawn = html;
    slot("sync").innerHTML = html;
  };
  const unsubs = [
    countsAtom.subscribe((counts) => {
      slot("waiting").innerHTML = waitingHtml(counts?.waiting ?? null);
    }),
    syncAtom.subscribe(drawSync),
  ];
  return () => {
    closed = true;
    window.clearInterval(tick);
    unsubs.forEach((unsub) => unsub());
    charts.forEach((c) => c.destroy());
  };
}

// ---- The day ----

function dayHtml(tasks: CalendarOccurrence[], overdue: Overview["overdue"]): string {
  const date = new Date();
  const now = date.getHours() * 60 + date.getMinutes();
  const placed = place(tasks);
  const { from, to } = hoursShown(placed, now);
  const at = (minutes: number): number => (minutes - from * 60) / ((to - from) * 60);
  // What is on now, else the first one still to come.
  const next = placed.find((p) => !p.task.done && p.end > now);

  const hours = Array.from({ length: to - from }, (_, i) => `<span class="day-hour" style="--at:${i / (to - from)}" aria-hidden="true">${String(from + i).padStart(2, "0")}</span>`);
  const events = placed.map(
    (p) => `<a class="day-event${p.task.done ? " is-done" : p === next ? " is-next" : ""}" href="${link("calendar", p.task.taskId)}"
      style="--at:${at(p.start)};--long:${(p.end - p.start) / ((to - from) * 60)};--lane:${p.lane / p.lanes};--width:${1 / p.lanes}"><span>${escapeHtml(p.task.title)}</span><small>${taskTime(p.task)}</small></a>`,
  );
  const late = overdue.map((t) => `<a class="is-late" href="${link("calendar", t.id)}"><span>${escapeHtml(t.title)}</span><span class="ui-state-waiting">since ${shortDay(t.day)}</span></a>`);
  const loose = tasks
    .filter((t) => t.startTimeMinutes === null)
    .map((t) => `<a${t.done ? ` class="is-done"` : ""} href="${link("calendar", t.taskId)}"><span>${escapeHtml(t.title)}</span>${t.done ? "<span>Done</span>" : ""}</a>`);
  return `
    <header><h1>${date.toLocaleDateString(undefined, { weekday: "long" })}</h1><span class="day-quiet">${date.toLocaleDateString(undefined, { day: "numeric", month: "short" })}</span><a class="ui-link" href="${link("calendar")}">Calendar</a></header>
    ${late.length + loose.length ? `<div class="day-loose">${[...late, ...loose].join("")}</div>` : ""}
    <div class="day-hours" style="--hours:${to - from}">${hours.join("")}${events.join("")}<span class="day-now" style="--at:${at(now)}" role="img" aria-label="Now"></span></div>`;
}

// ---- Sync ----

/** `code` is the pairing code's image, empty while there is none. */
function syncHtml(info: SyncInfo | null, code: string): string {
  const heading = `<h2><a href="${link("settings", "sync")}">Sync</a></h2>`;
  if (!info) return `<div class="day-figure">${heading}</div>`;
  const list = sources(info).map(
    (s) => `<a href="${link("settings", s.section)}"><span class="day-quiet">${escapeHtml(s.name)}</span><span${s.state ? ` class="ui-state-${s.state}"` : ""}>${escapeHtml(s.words)}</span></a>`,
  );
  const open = `<a class="ui-button ui-button-main" href="${link("settings", "sync")}">Open Sync</a>`;
  const stuck = pairingProblem(info);
  const pair = !info.isListening ? open : stuck ? `<small>${escapeHtml(stuck)}</small>` : code ? `<img src="${code}" alt="Pairing code to scan with the phone" /><small>Scan with maia on the phone to pair it</small>` : "";
  return `
    <div class="day-figure">${heading}<p class="ui-state-${info.isListening ? "done" : "failed"}">${info.isListening ? "Server running" : "Server is down"}</p><small>${info.isListening ? "Everything you change is saved." : "You can look at everything, but nothing can be saved."}</small></div>
    <div class="day-sources">${list.join("")}</div>
    <div class="day-pair">${pair}</div>`;
}

// ---- Waiting ----

function waitingHtml(waiting: DashboardCounts["waiting"] | null): string {
  if (!waiting) return "<h2>Waiting for you</h2>";
  const rows: [n: number, one: string, many: string, action: string, view: ViewId][] = [
    [waiting.receiptsToCheck, "receipt to check", "receipts to check", "Check", "receipts"],
    [waiting.receiptsFailed, "receipt no model could read", "receipts no model could read", "Open", "receipts"],
    [waiting.statements, "statement to import", "statements to import", "Import", "statements"],
  ];
  const open = rows.filter(([n]) => n > 0);
  // Only the first is the main one: it is where to start.
  const html = open.map(
    ([n, one, many, action, view], i) =>
      `<div><strong>${n.toLocaleString()}</strong><span>${n === 1 ? one : many}</span><a class="ui-button${i ? "" : " ui-button-main"}" href="${link(view)}" data-waiting="${view}" aria-label="${action} ${n === 1 ? one : many}">${action}</a></div>`,
  );
  return `<h2>Waiting for you</h2>${html.join("") || `<p class="day-quiet">Nothing. Receipts and statements are all dealt with.</p>`}`;
}

// ---- Rows ----

function figure(title: string, view: ViewId, value: string, unit: string, detail: string): string {
  return `<div class="day-figure"><h2><a href="${link(view)}">${escapeHtml(title)}</a></h2>${value ? `<p><strong>${escapeHtml(value)}</strong><span class="day-quiet">${escapeHtml(unit)}</span></p>` : ""}${detail ? `<small>${escapeHtml(detail)}</small>` : ""}</div>`;
}

function chart(name: (typeof CHARTED)[number], says: string, left: string, right: string): string {
  return `<div><div class="day-chart"><canvas data-chart="${name}" role="img" aria-label="${escapeHtml(says)}"></canvas></div><div class="day-caption"><small>${escapeHtml(left)}</small><small>${escapeHtml(right)}</small></div></div>`;
}

function foodHtml({ days, today, average, averageDays }: Overview["food"]): string {
  if (!today && !days.some((d) => d.total)) return figure("Food", "meals", "", "", "No meals logged in the last two weeks.");
  const usual = average ? `You average ${whole(average.calories)} a day${averageDays < 7 ? `, from the ${averageDays} logged of the last 7` : ""}` : "";
  const macro = (name: string, pick: (n: Nutrients) => number, color: number): string => {
    const [eaten, goal] = [today ? pick(today) : 0, average ? pick(average) : 0];
    return `<span>${name}</span><i style="--part:${goal ? Math.min(1, eaten / goal) : 0};--color:var(--p-data-${color})"></i><span>${whole(eaten)} <small>${goal ? `/ ${whole(goal)} g` : "g"}</small></span>`;
  };
  return (
    figure("Food", "meals", today ? whole(today.calories) : "0", "kcal so far", usual) +
    `<div class="day-macros">${macro("Protein", (n) => n.protein, 1)}${macro("Carbs", (n) => n.carbs, 2)}${macro("Fat", (n) => n.fat, 3)}</div>` +
    chart("food", "Calories per day, the last 14 days and today", shortDay(days[0].day), "Today")
  );
}

function trainingHtml(weeks: Overview["training"]): string {
  if (!weeks.some((w) => w.workouts > 0)) return figure("Training", "workouts", "", "", "No workouts in the last 12 weeks.");
  const week = weeks[weeks.length - 1];
  const detail = week.workouts ? `${week.workouts} workout${week.workouts === 1 ? "" : "s"}, ${whole(week.kcal)} kcal burned` : "No workout yet this week";
  const missing = notEstimated(weeks);
  return (
    figure("Training", "workouts", whole(week.volumeKg), "kg this week", detail) +
    chart("volume", "Kilos lifted per week, the last 12 weeks", "Volume", "12 weeks") +
    chart("energy", "Calories burned per week, the last 12 weeks", "Calories burned", "12 weeks") +
    (missing ? `<small style="grid-column: 1 / -1">${escapeHtml(missing)}</small>` : "")
  );
}

function monthNames(month: string): [current: string, previous: string] {
  const d = dayDate(month);
  const name = (x: Date): string => x.toLocaleDateString(undefined, { month: "long" });
  return [name(d), name(new Date(d.getFullYear(), d.getMonth() - 1, 1))];
}

function spendingHtml(s: Overview["spending"], currency: string): string {
  const total = s.current[s.current.length - 1] ?? 0;
  if (total === 0 && !s.previous.some((v) => v > 0)) return figure("Spending", "transactions", "", "", "None yet. It comes in with your statements.");
  const [name, before] = monthNames(s.month);
  const other = total - s.categories.reduce((sum, c) => sum + c.total, 0);
  const parts = s.categories.map((c, i) => ({ name: c.category, total: c.total, color: `var(--p-data-${i + 1})` }));
  if (Math.round(other) > 0) parts.push({ name: "Other", total: other, color: "var(--p-muted)" });
  return (
    figure(`Spending in ${name}`, "transactions", whole(total), currency, spendingComparison(s)) +
    `<div class="day-wide">
      ${chart("spending", `Spending added up by day, ${name} against ${before}`, `${name}, over ${before} in grey`, "")}
      <div class="day-split" aria-hidden="true">${parts.map((p) => `<i style="--part:${Math.max(0, p.total)};--color:${p.color}"></i>`).join("")}</div>
      <div class="day-key">${parts.map((p) => `<span style="--color:${p.color}"><i></i>${escapeHtml(p.name)} <strong>${whole(p.total)}</strong></span>`).join("")}</div>
    </div>`
  );
}

// ---- Charts ----

const weekHeading =
  (weeks: Overview["training"]) =>
  (i: number): string =>
    `Week of ${shortDay(weeks[i].week)}, ${weeks[i].workouts} workout${weeks[i].workouts === 1 ? "" : "s"}`;

const drawChart: Record<(typeof CHARTED)[number], (canvas: HTMLCanvasElement, o: Overview) => DrawnChart> = {
  food: (canvas, { food }) =>
    glanceBars(canvas, {
      labels: [...food.days.map((d) => d.day), "today"],
      values: [...food.days.map((d) => d.total?.calories ?? null), food.today?.calories ?? 0],
      format: (v) => `${whole(v)} kcal`,
      heading: (i) => (i < food.days.length ? longDay(food.days[i].day) : "Today so far"),
      color: 0,
      usual: food.average?.calories ?? null,
    }),
  volume: (canvas, { training }) =>
    glanceBars(canvas, { labels: training.map((w) => w.week), values: training.map((w) => w.volumeKg), format: (v) => `${whole(v)} kg`, heading: weekHeading(training), color: 0, usual: usualWeek(training, (w) => w.volumeKg) }),
  energy: (canvas, { training }) =>
    glanceBars(canvas, { labels: training.map((w) => w.week), values: training.map((w) => w.kcal), format: (v) => `${whole(v)} kcal`, heading: weekHeading(training), color: 1, usual: usualWeek(training, (w) => w.kcal) }),
  spending: (canvas, { spending }) => {
    const [name, before] = monthNames(spending.month);
    return glanceLine(canvas, {
      labels: Array.from({ length: Math.max(spending.current.length, spending.previous.length) }, (_, i) => String(i + 1)),
      series: [{ name, values: spending.current }, { name: before, values: spending.previous }],
      format: whole,
      heading: (i) => `Up to day ${i + 1}`,
    });
  },
};
