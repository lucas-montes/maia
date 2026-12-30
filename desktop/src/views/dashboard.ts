import { formatAddress } from "../lib/address";
import { READ_WHAT_IS_LEFT, runWhat, type Run } from "../lib/workflows";
import { when } from "../lib/syncText";
import { api, type DashboardCounts, type Envelope, type Overview, type SyncInfo, type Timeline } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { basisWords, dayStart, macroShares, points, restingPoint, type Point } from "../lib/energy";
import { dayDate, inOrder, taskTime } from "../lib/overviewText";
import { addDaysMs, buildOccurrences, startOfDayMs, type CalendarOccurrence } from "../lib/recurrence";
import { pairingCode, pairingProblem } from "../lib/pairing";
import { countsAtom, syncAtom, type ViewId } from "../lib/stores";
import { sources } from "../lib/syncText";
import { hoursShown, place } from "../lib/timeline";
import { chartInk, chartMuted, dataColor, pastColor } from "../lib/chartTheme";
import { laneChart, type DrawnChart, type Lane } from "../ui/chart";
import { errorText, problem } from "../ui/parts";
import { openStage } from "../ui/queuePage";
import { DEFAULT_RANGE, isoDay, parseRange, plusDays, rangeHtml, wireRange, type DayRange } from "../ui/range";

const CANCELLED = 2;

const whole = (n: number): string => Math.round(n).toLocaleString();
const shortDay = (day: string): string => dayDate(day).toLocaleDateString(undefined, { day: "numeric", month: "short" });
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

/** The days of `range`; "all" asks for every day from the first with data. */
function loadDays(range: string): Promise<Timeline> {
  const r = parseRange(range, Date.now(), null);
  return unwrap(api.getTimeline({ from: range === "all" ? null : isoDay(r.from), to: isoDay(plusDays(r.to, -1)) }));
}

/** Kept between visits, so the page is there at once. */
let last: Data | null = null;
let lastDays: { range: string; timeline: Timeline } | null = null;
/** The range the chart shows, kept while the app is open. */
let range = DEFAULT_RANGE;

const LANES = ["energy", "macros", "weight", "training", "spending"] as const;
type LaneId = (typeof LANES)[number];
const HIDDEN_KEY = "maia.overview.hiddenLanes";

function hiddenLanes(): Set<LaneId> {
  try {
    return new Set((JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? "[]") as string[]).filter((x): x is LaneId => (LANES as readonly string[]).includes(x)));
  } catch {
    return new Set();
  }
}

function saveHidden(hidden: Set<LaneId>): void {
  try {
    localStorage.setItem(HIDDEN_KEY, JSON.stringify([...hidden]));
  } catch {
    // Not kept: the choice still holds until the app closes.
  }
}

/** Overview: the day as a timeline; beside it how syncing goes and the code to
 *  pair a phone, what is waiting for the user, and every day of a range on one
 *  time axis: food against TDEE, macros, weight, training and spending. */
export function mount(root: HTMLElement): () => void {
  const view = el(`
    <div class="day-page">
      <section class="day" aria-label="Today" data-slot="day"></section>
      <div class="day-rest">
        <div data-slot="problem"></div>
        <section class="day-row day-sync" aria-label="Sync" data-slot="sync"></section>
        <section class="day-waiting" data-slot="waiting"></section>
        <p class="ui-note day-scheduled" data-slot="scheduled"></p>
        <section class="day-days" aria-label="Your days">
          <div class="day-days-head"><h2>Your days</h2><div data-slot="range"></div></div>
          <div class="day-chips" role="group" aria-label="Lanes shown" data-slot="chips"></div>
          <div class="day-readout" aria-live="polite" data-slot="readout"></div>
          <div class="ui-chart day-lanes" data-slot="lanes"></div>
          <p class="ui-note" data-slot="basis"></p>
        </section>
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
  let closed = false;
  let drawn = "";

  const draw = (data: Data): void => {
    const key = JSON.stringify(data);
    if (key === drawn) return;
    drawn = key;
    slot("day").innerHTML = dayHtml(data.tasks, data.overview.overdue);
    slot("scheduled").innerHTML = scheduledHtml(data.overview.lastScheduledRun);
  };

  const refresh = async (): Promise<void> => {
    try {
      last = await load();
      if (closed) return;
      slot("problem").innerHTML = "";
      draw(last);
      if (lastDays) days.draw(lastDays.timeline, last.currency);
    } catch (e) {
      if (!closed) slot("problem").innerHTML = problem(`Could not load the overview: ${errorText(e)}`);
    }
  };

  const days = yourDays(slot, () => last?.currency ?? "EUR", () => closed);

  if (last && last.today === startOfDayMs(Date.now())) draw(last);
  else slot("day").innerHTML = dayHtml([], []);
  if (lastDays && lastDays.range === range) days.draw(lastDays.timeline, last?.currency ?? "EUR");
  void refresh();
  void days.load();
  // Every minute the clock moves on, and with it what comes next.
  const tick = window.setInterval(() => {
    if (last && last.today !== startOfDayMs(Date.now())) {
      void refresh();
      void days.load();
    } else if (last) slot("day").innerHTML = dayHtml(last.tasks, last.overview.overdue);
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
    days.close();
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
    [waiting.suggestions ?? 0, "suggestion to decide", "suggestions to decide", "Decide", "suggestions"],
  ];
  const open = rows.filter(([n]) => n > 0);
  // Only the first is the main one: it is where to start.
  const html = open.map(
    ([n, one, many, action, view], i) =>
      `<div><strong>${n.toLocaleString()}</strong><span>${n === 1 ? one : many}</span><a class="ui-button${i ? "" : " ui-button-main"}" href="${link(view)}" data-waiting="${view}" aria-label="${action} ${n === 1 ? one : many}">${action}</a></div>`,
  );
  return `<h2>Waiting for you</h2>${html.join("") || `<p class="day-quiet">Nothing. Receipts and statements are all dealt with.</p>`}`;
}


// ---- Your days ----

const LANE_NAMES: Record<LaneId, string> = { energy: "Energy", macros: "Macros", weight: "Weight", training: "Training", spending: "Spending" };

const pointLabel = (p: Point): string => dayDate(p.first).toLocaleDateString(undefined, { day: "numeric", month: "short" });

/** The lanes, top first, each in its own units. */
function lanesOf(list: Point[], currency: string): [LaneId, Lane][] {
  const kcal = (v: number): string => whole(v);
  const shares = list.map((p) => macroShares(p.eaten));
  return [
    [
      "energy",
      {
        name: "Energy, kcal",
        weight: 4,
        format: kcal,
        series: [
          { name: "Eaten", kind: "bar", values: list.map((p) => p.eaten?.calories ?? null), color: pastColor(0) },
          { name: "TDEE by formula", kind: "line", values: list.map((p) => p.tdee), color: chartMuted, dashed: true },
          { name: "TDEE seen", kind: "line", values: list.map((p) => p.observedTdee), color: dataColor(1) },
          { name: "Trend", kind: "line", values: list.map((p) => p.intakeTrend), color: chartInk },
        ],
      },
    ],
    [
      "macros",
      {
        name: "Macros, % of kcal",
        weight: 1.6,
        format: (v) => `${Math.round(v)}%`,
        stacked: true,
        max: 100,
        // The same colors as on Meals: protein, carbs, fat.
        series: [
          { name: "Protein", kind: "bar", values: shares.map((s) => s?.protein ?? null), color: dataColor(1) },
          { name: "Carbs", kind: "bar", values: shares.map((s) => s?.carbs ?? null), color: dataColor(2) },
          { name: "Fat", kind: "bar", values: shares.map((s) => s?.fat ?? null), color: dataColor(0) },
        ],
      },
    ],
    [
      "weight",
      {
        name: "Weight, kg",
        weight: 2,
        format: (v) => v.toFixed(1),
        fromLowest: true,
        series: [
          { name: "Weigh-ins", kind: "dots", values: list.map((p) => p.weightKg), color: chartMuted },
          { name: "Trend", kind: "line", values: list.map((p) => p.weightTrend), color: dataColor(3) },
        ],
      },
    ],
    [
      "training",
      {
        name: "Training, kcal",
        weight: 1.3,
        format: kcal,
        series: [{ name: "Burned", kind: "bar", values: list.map((p) => (p.workouts.length ? p.workouts.reduce((s, w) => s + w.kcal, 0) : null)), color: dataColor(4) }],
      },
    ],
    [
      "spending",
      {
        name: `Spending, ${currency}`,
        weight: 1.6,
        format: kcal,
        series: [{ name: "Spent", kind: "bar", values: list.map((p) => (p.spent > 0 ? p.spent : null)), color: pastColor(1) }],
      },
    ],
  ];
}

/** Every visible lane's values for one day or week. */
function readoutHtml(p: Point, by: "day" | "week", today: string, currency: string, hidden: Set<LaneId>): string {
  const title =
    by === "day"
      ? `${dayDate(p.first).toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })}${p.first === today ? ", so far" : ""}`
      : `Week of ${pointLabel(p)}, ${p.logged} of ${p.days} days logged`;
  const part = (lane: LaneId, html: string): string => (hidden.has(lane) ? "" : `<span>${html}</span>`);
  const em = (words: string): string => `<em>${escapeHtml(words)}</em>`;
  const eaten = p.eaten ? `${whole(p.eaten.calories)} kcal` : "nothing logged";
  const workouts = p.workouts.length
    ? p.workouts.map((w) => `${escapeHtml(w.name)} ${w.partial ? "≥ " : ""}${whole(w.kcal)} kcal${w.volumeKg > 0 ? `, ${whole(w.volumeKg)} kg lifted` : ""}`).join("; ")
    : by === "day"
      ? "rest day"
      : "no workout";
  return [
    `<strong>${escapeHtml(title)}</strong>`,
    part("energy", `${em(by === "day" ? "Eaten" : "Eaten a day")} ${eaten} ${em("· trend")} ${p.intakeTrend === null ? "–" : whole(p.intakeTrend)} ${em("· TDEE")} ${whole(p.tdee)}${p.observedTdee === null ? "" : ` ${em("· seen")} ${whole(p.observedTdee)}`}`),
    part("macros", p.eaten ? `${em("P")} ${whole(p.eaten.protein)} g ${em("C")} ${whole(p.eaten.carbs)} g ${em("F")} ${whole(p.eaten.fat)} g` : `${em("Macros")} –`),
    part("weight", `${em("Weight")} ${p.weightKg === null ? "no weigh-in" : `${p.weightKg.toFixed(1)} kg`}${p.weightTrend === null ? "" : ` ${em("· trend")} ${p.weightTrend.toFixed(1)} kg`}`),
    part("training", `${em("Training")} ${workouts}`),
    part("spending", `${em("Spent")} ${p.spent.toFixed(2)} ${escapeHtml(currency)}`),
  ].join("");
}

/** The days of the chosen range on one time axis, with the lanes to show, the
 *  readout for the day pointed at, and where TDEE comes from. */
function yourDays(slot: (name: string) => HTMLElement, currency: () => string, closed: () => boolean) {
  let chart: DrawnChart | null = null;
  let shown: { list: Point[]; by: "day" | "week"; timeline: Timeline } | null = null;
  let hidden = hiddenLanes();
  let asked = 0;

  const daysOf = (t: Timeline): DayRange => ({ from: dayStart(t.from).getTime(), to: plusDays(dayStart(t.to).getTime(), 1) });
  const drawRange = (r: DayRange): void => {
    slot("range").innerHTML = rangeHtml(range, r, Date.now());
  };
  const readout = (index: number | null): void => {
    if (!shown) return;
    const at = index ?? restingPoint(shown.list, shown.timeline.today);
    slot("readout").innerHTML = at < 0 ? "" : readoutHtml(shown.list[at], shown.by, shown.timeline.today, currency(), hidden);
  };

  const draw = (t: Timeline, cur: string): void => {
    chart?.destroy();
    chart = null;
    const { by, points: list } = points(t);
    shown = { list, by, timeline: t };
    drawRange(daysOf(t));
    slot("chips").innerHTML = LANES.map((id) => `<button type="button" class="day-chip" data-lane="${id}" aria-pressed="${!hidden.has(id)}">${LANE_NAMES[id]}</button>`).join("");
    slot("basis").textContent = basisWords(t.basis);
    const lanes = lanesOf(list, cur).filter(([id]) => !hidden.has(id)).map(([, lane]) => lane);
    const holder = slot("lanes");
    if (!lanes.length) {
      holder.style.height = "";
      holder.innerHTML = `<p class="ui-note">Every lane is hidden. Pick one above to see it.</p>`;
    } else {
      holder.style.height = `${lanes.reduce((s, l) => s + l.weight, 0) * 2.4 + 2}rem`;
      const says = `${by === "day" ? "Each day" : "Each week"} from ${shortDay(t.from)} to ${shortDay(t.to)}: ${lanes.map((l) => l.name).join("; ")}`;
      holder.innerHTML = `<canvas role="img" aria-label="${escapeHtml(says)}"></canvas>`;
      chart = laneChart(holder.querySelector("canvas")!, { labels: list.map(pointLabel), lanes, onPoint: readout });
    }
    readout(null);
  };

  const load = async (): Promise<void> => {
    const want = range;
    const ticket = ++asked;
    try {
      const t = await loadDays(want);
      if (closed() || ticket !== asked) return;
      lastDays = { range: want, timeline: t };
      draw(t, currency());
    } catch (e) {
      if (!closed() && ticket === asked) slot("lanes").innerHTML = problem(`Could not load your days: ${errorText(e)}`);
    }
  };

  const unwireRange = wireRange(
    slot("range"),
    () => (shown ? daysOf(shown.timeline) : parseRange(range, Date.now(), null)),
    (value) => {
      range = value;
      drawRange(parseRange(value, Date.now(), shown ? dayStart(shown.timeline.from).getTime() : null));
      void load();
    },
  );
  const chips = (event: Event): void => {
    const id = (event.target as HTMLElement).closest<HTMLElement>("[data-lane]")?.dataset.lane as LaneId | undefined;
    if (!id || !shown) return;
    hidden = new Set(hidden);
    if (hidden.has(id)) hidden.delete(id);
    else hidden.add(id);
    saveHidden(hidden);
    draw(shown.timeline, currency());
  };
  slot("chips").addEventListener("click", chips);
  drawRange(parseRange(range, Date.now(), null));

  return {
    load,
    draw,
    close: (): void => {
      unwireRange();
      slot("chips").removeEventListener("click", chips);
      chart?.destroy();
    },
  };
}

// ---- The scheduled reading ----

/** The last run of "Read what is left", one line; nothing before the first. */
export function scheduledHtml(run: Run | null | undefined): string {
  if (!run) return "";
  const said = run.state === "running" ? `reading now, since ${when(run.startedAt)}` : `${when(run.startedAt)}: ${runWhat(run)}`;
  return `Scheduled reading, ${escapeHtml(said)}. <a href="${link("workflows", READ_WHAT_IS_LEFT)}">See the runs</a>`;
}
