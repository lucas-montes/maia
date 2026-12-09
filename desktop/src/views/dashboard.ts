import { formatAddress } from "../lib/address";
import { api, type DashboardCounts, type Envelope, type Overview } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { dayDate, inOrder, notEstimated, spendingComparison, taskTime } from "../lib/overviewText";
import { addDaysMs, buildOccurrences, startOfDayMs, type CalendarOccurrence } from "../lib/recurrence";
import { countsAtom, type ViewId } from "../lib/stores";
import { barChart, lineChart, type DrawnChart } from "../ui/chart";
import { errorText, problem, section } from "../ui/parts";

const CANCELLED = 2;

const whole = (n: number): string => Math.round(n).toLocaleString();
const shortDay = (day: string): string => dayDate(day).toLocaleDateString(undefined, { day: "numeric", month: "short" });
const longDay = (day: string): string => dayDate(day).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });

interface Data {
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
  return { overview, tasks: inOrder(buildOccurrences(current, today, today)), currency };
}

/** Kept between visits, so the page is there at once. */
let last: Data | null = null;

/** Overview: what is waiting for the user, today, and how food, training and
 *  spending are going. */
export function mount(root: HTMLElement): () => void {
  const view = el(`
    <div class="ui-page">
      <header class="ui-head"><h1>Overview</h1><span class="ui-note">${new Date().toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" })}</span></header>
      <div data-slot="problem"></div>
      <div class="ui-cards">
        <div class="ui-cards-now"><div data-slot="process"></div><div data-slot="tasks"></div></div>
        <div data-slot="food"></div><div data-slot="spending"></div>
        <div data-slot="volume"></div><div data-slot="energy"></div>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
  let charts: DrawnChart[] = [];
  let closed = false;
  let drawn = "";

  const draw = (data: Data): void => {
    const key = JSON.stringify(data);
    if (key === drawn) return;
    drawn = key;
    charts.forEach((c) => c.destroy());
    charts = [];
    const { food, training, spending, overdue } = data.overview;
    slot("tasks").innerHTML = tasksCard(data.tasks, overdue);

    slot("food").innerHTML = foodCard(food);
    slot("spending").innerHTML = spendingCard(spending, data.currency);
    const trained = training.some((w) => w.workouts > 0);
    const week = training[training.length - 1];
    slot("volume").innerHTML = card("Training volume", "workouts", trained ? `${whole(week.volumeKg)} kg this week` : "", "", trained ? chartHtml("Kilos lifted per week, last 12 weeks") : empty("No workouts in the last 12 weeks."));
    slot("energy").innerHTML = card("Calories burned training", "workouts", trained ? `${whole(week.kcal)} kcal this week` : "", "", trained ? `${chartHtml("Calories burned per week, last 12 weeks")}${note(notEstimated(training))}` : empty("No workouts in the last 12 weeks."));

    const canvas = (name: string): HTMLCanvasElement | null => slot(name).querySelector("canvas");
    const foodCanvas = canvas("food");
    if (foodCanvas) {
      charts.push(
        barChart(foodCanvas, {
          labels: food.days.map((d) => String(dayDate(d.day).getDate())),
          values: food.days.map((d) => d.total?.calories ?? null),
          format: (v) => `${whole(v)} kcal`,
          heading: (i) => longDay(food.days[i].day),
        }),
      );
    }
    const spendingCanvas = canvas("spending");
    if (spendingCanvas) {
      const days = Math.max(spending.current.length, spending.previous.length);
      const [name, before] = monthNames(spending.month);
      charts.push(
        lineChart(spendingCanvas, {
          labels: Array.from({ length: days }, (_, i) => String(i + 1)),
          series: [{ name, values: spending.current }, { name: before, values: spending.previous }],
          format: whole,
          heading: (i) => `Up to day ${i + 1}`,
        }),
      );
    }
    const weeks = { labels: training.map((w) => shortDay(w.week)), heading: (i: number) => `Week of ${shortDay(training[i].week)}, ${training[i].workouts} workout${training[i].workouts === 1 ? "" : "s"}` };
    const volumeCanvas = canvas("volume");
    if (volumeCanvas) charts.push(barChart(volumeCanvas, { ...weeks, values: training.map((w) => w.volumeKg), format: (v) => `${whole(v)} kg` }));
    const energyCanvas = canvas("energy");
    if (energyCanvas) charts.push(barChart(energyCanvas, { ...weeks, values: training.map((w) => w.kcal), format: (v) => `${whole(v)} kcal` }));
  };

  if (last) draw(last);
  load()
    .then((data) => {
      last = data;
      if (!closed) draw(data);
    })
    .catch((e) => {
      if (!closed) slot("problem").innerHTML = problem(`Could not load the overview: ${errorText(e)}`);
    });
  const unsub = countsAtom.subscribe((counts) => {
    slot("process").innerHTML = processCard(counts?.waiting ?? null);
  });
  return () => {
    closed = true;
    unsub();
    charts.forEach((c) => c.destroy());
  };
}

// ---- Cards ----

function card(title: string, opens: ViewId, value: string, detail: string, body: string): string {
  const names: Partial<Record<ViewId, string>> = { workouts: "Workouts", meals: "Meals", transactions: "Transactions", calendar: "Calendar" };
  const link = names[opens] ? `<a class="ui-link" href="${formatAddress({ view: opens, item: null })}">${names[opens]}</a>` : "";
  const headline = value ? `<p class="ui-headline"><strong>${escapeHtml(value)}</strong>${detail ? ` <span>${escapeHtml(detail)}</span>` : ""}</p>` : "";
  return section(title, `<div class="ui-card">${headline}${body}</div>`, link);
}

const chartHtml = (says: string): string => `<div class="ui-chart"><canvas role="img" aria-label="${escapeHtml(says)}"></canvas></div>`;
const empty = (words: string): string => `<span>${escapeHtml(words)}</span>`;
const note = (words: string): string => (words ? `<span class="ui-note">${escapeHtml(words)}</span>` : "");

function processCard(waiting: DashboardCounts["waiting"] | null): string {
  if (!waiting) return section("To process", `<div class="ui-card"></div>`);
  const rows: [number, string, string, ViewId][] = [
    [waiting.receiptsToCheck, "receipt to check", "receipts to check", "receipts"],
    [waiting.receiptsFailed, "receipt that could not be read", "receipts that could not be read", "receipts"],
    [waiting.statements, "statement to import", "statements to import", "statements"],
  ];
  const open = rows.filter(([n]) => n > 0);
  if (!open.length) return section("To process", `<div class="ui-card">${empty("Nothing is waiting for you.")}</div>`);
  return section(
    "To process",
    `<div class="ui-rows">${open
      .map(([n, one, many, view]) => `<a href="${formatAddress({ view, item: null })}"><strong class="ui-state-waiting">${n.toLocaleString()}</strong><span>${n === 1 ? one : many}</span></a>`)
      .join("")}</div>`,
  );
}

function tasksCard(tasks: CalendarOccurrence[], overdue: Overview["overdue"]): string {
  const row = (id: string, time: string, title: string, side = ""): string =>
    `<a href="${escapeHtml(formatAddress({ view: "calendar", item: id }))}"><span class="ui-note">${escapeHtml(time)}</span><span>${escapeHtml(title)}</span>${side}</a>`;
  const late = overdue.map((t) => row(t.id, shortDay(t.day), t.title, `<span class="ui-state-waiting">Overdue</span>`));
  const today = tasks.map((t) => row(t.taskId, taskTime(t), t.title, t.done ? `<span class="ui-state-done">Done</span>` : ""));
  const link = `<a class="ui-link" href="${formatAddress({ view: "calendar", item: null })}">Calendar</a>`;
  const body = late.length + today.length ? `<div class="ui-rows ui-rows-timed">${[...late, ...today].join("")}</div>` : `<div class="ui-card">${empty("Nothing planned for today.")}</div>`;
  return section("Tasks", body, link);
}

function foodCard({ average, averageDays, days, today }: Overview["food"]): string {
  if (!days.some((d) => d.total)) return card("Calories and macros", "meals", "", "", empty("No meals logged in the last 14 days."));
  const macros = average
    ? `<dl class="ui-figures">${([["Protein", average.protein], ["Carbs", average.carbs], ["Fat", average.fat]] as const).map(([name, g]) => `<div><dt>${name}</dt><dd>${whole(g)} g</dd></div>`).join("")}<div><dt>Today so far</dt><dd>${today ? `${whole(today.calories)} kcal` : "Nothing yet"}</dd></div></dl>`
    : "";
  const over = averageDays === 7 ? "a day, last 7 days" : `a day, over the ${averageDays} logged of the last 7`;
  return card("Calories and macros", "meals", average ? `${whole(average.calories)} kcal` : "", over, `${macros}${chartHtml("Calories per day, last 14 full days")}`);
}

function monthNames(month: string): [current: string, previous: string] {
  const d = dayDate(month);
  const name = (x: Date): string => x.toLocaleDateString(undefined, { month: "long" });
  return [name(d), name(new Date(d.getFullYear(), d.getMonth() - 1, 1))];
}

function spendingCard(s: Overview["spending"], currency: string): string {
  const [name, before] = monthNames(s.month);
  const total = s.current[s.current.length - 1] ?? 0;
  const title = `Spending in ${name}`;
  if (total === 0 && !s.previous.some((v) => v > 0)) return card("Spending", "transactions", "", "", empty("No spending yet. It comes in with your statements."));
  const key = `<div class="ui-key"><span><i style="background: var(--p-accent)"></i>${escapeHtml(name)}</span><span><i style="background: var(--p-muted)"></i>${escapeHtml(before)}</span></div>`;
  const categories = `<dl class="ui-figures">${s.categories.slice(0, 4).map((c) => `<div><dt>${escapeHtml(c.category)}</dt><dd>${whole(c.total)}</dd></div>`).join("")}</dl>`;
  return card(title, "transactions", `${whole(total)} ${currency}`, spendingComparison(s), `${categories}${chartHtml(`Spending added up by day, ${name} against ${before}`)}${key}`);
}
