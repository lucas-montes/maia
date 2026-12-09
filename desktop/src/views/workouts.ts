import { formatAddress } from "../lib/address";
import { api, type WorkoutRow } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { amountText, dayDate, durationText, kgText, minutesOf, mondayOf, setsText, shortDate, trainingCalendar, unfinished, weekText, weekTitle, weekTotals, type TrainingCalendar, type WeekTotal } from "../lib/training";
import { mountListPage } from "../ui/listPage";
import { stateLabel } from "../ui/parts";
import { mountWorkout } from "./workout";

async function load(): Promise<WorkoutRow[]> {
  const res = await api.listWorkouts();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  return res.data;
}

const NO_TEMPLATE = "-";

// ---- The calendar of the last 26 weeks ----

const CELL = 14;
const GAP = 3;
const LEFT = 30;
const TOP = 16;

function calendarSvg(cal: TrainingCalendar): string {
  const step = CELL + GAP;
  const width = LEFT + cal.weeks.length * step;
  const height = TOP + 7 * step;
  const today = new Date().setHours(0, 0, 0, 0);
  const labels = ["Mon", "", "Wed", "", "Fri", "", "Sun"].map((t, d) => (t ? `<text x="0" y="${TOP + d * step + CELL - 3}">${t}</text>` : "")).join("");
  let lastMonth = -1;
  const cells = cal.weeks
    .map((w, i) => {
      const x = LEFT + i * step;
      const month = new Date(w.monday).getMonth();
      const label = month !== lastMonth && i < cal.weeks.length - 1 ? `<text x="${x}" y="10">${new Date(w.monday).toLocaleDateString(undefined, { month: "short" })}</text>` : "";
      lastMonth = month;
      const days = w.days
        .filter((d) => !d.future)
        .map((d, k) => {
          const y = TOP + k * step;
          const rect = `<rect x="${x}" y="${y}" width="${CELL}" height="${CELL}" rx="3" class="cal-${d.level}${d.date === today ? " cal-today" : ""}"></rect>`;
          if (!d.workouts.length) return rect;
          const words = `${dayDate(d.date)}: ${d.workouts.map((x) => [x.name || "Workout", amountText(x)].filter(Boolean).join(", ")).join("; ")}`;
          return `<a href="${escapeHtml(formatAddress({ view: "workouts", item: d.workouts[0].id }))}" aria-label="${escapeHtml(words)}"><title>${escapeHtml(words)}</title>${rect}</a>`;
        })
        .join("");
      return label + days;
    })
    .join("");
  return `<svg class="training-calendar" viewBox="0 0 ${width} ${height}" style="max-width:${width * 1.4}px" role="group" aria-label="Training days, last ${cal.weeks.length} weeks">${labels}${cells}</svg>`;
}

function calendarHtml(rows: WorkoutRow[]): string {
  if (!rows.length) return "";
  const cal = trainingCalendar(rows);
  const perWeek = cal.workouts / cal.weeks.length;
  const empty = cal.emptyWeeks;
  return `
    <section class="training-top" aria-label="The last ${cal.weeks.length} weeks">
      <div>
        ${calendarSvg(cal)}
        <div class="training-legend" aria-hidden="true"><span>Less</span><i class="cal-1"></i><i class="cal-2"></i><i class="cal-3"></i><span>More volume</span><i class="cal-cardio"></i><span>Cardio only</span></div>
      </div>
      <dl class="training-figures">
        <div><dt>Last ${cal.weeks.length} weeks</dt><dd><b>${cal.workouts.toLocaleString()}</b> <span>workouts, ${perWeek.toLocaleString(undefined, { maximumFractionDigits: 1 })} a week</span></dd></div>
        <div><dt>Weeks without training</dt><dd><b>${empty.length}</b>${empty.length ? ` <span>${escapeHtml(empty.slice(-3).map((m) => shortDate(m)).join(", "))}${empty.length > 3 ? " and earlier" : ""}</span>` : ""}</dd></div>
        ${cal.usual ? `<div><dt>Usual week</dt><dd><b>${escapeHtml(kgText(cal.usual.volumeKg))}</b> <span>${Math.round(cal.usual.kcal).toLocaleString()} kcal burned</span></dd></div>` : ""}
      </dl>
    </section>`;
}

// ---- The list ----

/** Workouts: the last 26 weeks as a calendar, then every workout by week. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountWorkout(root, item);
  let totals = new Map<number, WeekTotal>();
  return mountListPage<WorkoutRow>(root, {
    view: "workouts",
    title: "Workouts",
    noun: ["workout", "workouts"],
    id: (w) => w.id,
    load: async () => {
      const rows = await load();
      totals = weekTotals(rows);
      return rows;
    },
    above: { html: calendarHtml },
    text: (w) => [w.name, w.templateName ?? ""].join(" "),
    columns: [
      { title: "Date", sort: (w) => w.date, cell: (w) => `<span class="ui-note">${escapeHtml(dayDate(w.date))}</span>` },
      { title: "Workout", sort: (w) => w.name || "Workout", cell: (w) => `${escapeHtml(w.name || "Workout")}${unfinished(w) ? ` ${stateLabel("waiting", "Not finished")}` : ""}` },
      { title: "Template", sort: (w) => w.templateName, cell: (w) => `<span class="ui-note">${escapeHtml(w.templateName ?? "No template")}</span>`, hide: "medium" },
      { title: "Exercises", sort: (w) => w.exercises, cell: (w) => String(w.exercises), number: true, hide: "narrow" },
      { title: "Sets", sort: (w) => w.setsDone, cell: (w) => setsText(w), number: true },
      { title: "Time", sort: (w) => minutesOf(w), cell: (w) => escapeHtml(durationText(minutesOf(w))), number: true, hide: "narrow" },
      { title: "Volume", sort: (w) => (w.volumeKg > 0 ? w.volumeKg : null), cell: (w) => escapeHtml(amountText(w)), number: true },
      { title: "kcal", sort: (w) => w.kcal, cell: (w) => (w.kcal === null ? `<span class="ui-note" title="Not estimated: an exercise has no MET, or the time or a body weight is missing">–</span>` : Math.round(w.kcal).toLocaleString()), number: true, hide: "narrow" },
    ],
    filters: [
      {
        name: "template",
        all: "All templates",
        options: (rows) => {
          const names = new Map(rows.filter((w) => w.templateId && w.templateName).map((w) => [w.templateId!, w.templateName!]));
          const list: [string, string][] = [...names].sort((a, b) => a[1].localeCompare(b[1]));
          return rows.some((w) => !w.templateName) ? [...list, [NO_TEMPLATE, "No template"]] : list;
        },
        match: (w, value) => (value === NO_TEMPLATE ? !w.templateName : w.templateId === value),
      },
    ],
    group: (w) => {
      const monday = mondayOf(w.date);
      const t = totals.get(monday);
      return { key: String(monday), title: weekTitle(monday), detail: t ? weekText(t) : "" };
    },
    countNote: (rows) => (rows.length ? `since ${shortDate(rows[rows.length - 1].date)}` : ""),
    empty: { title: "No workouts yet", how: "Workouts recorded on the phone show up here after it syncs." },
    create: null,
  });
}
