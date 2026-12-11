import { formatAddress, goTo, NEW_ITEM } from "../lib/address";
import { api, type CalendarTask } from "../lib/api";
import { addDaysMs, buildOccurrences, startOfDayMs, type CalendarOccurrence } from "../lib/recurrence";
import { el, escapeHtml } from "../lib/dom";
import { calendarAtom, type CalendarGranularity } from "../lib/stores";
import { button, emptyList, errorText, problem } from "../ui/parts";
import { mountTaskPage } from "./taskPage";

/**
 * The tasks by month, week or day, with the nearest time-blocked one beside
 * them. An event is a task, with a page of its own (`taskPage.ts`) to read,
 * create, edit and delete it; going back from it shows the day it is on.
 *
 * Recurring tasks are expanded here for whatever range is on screen
 * (`buildOccurrences`, see lib/recurrence.ts): the read returns the rows only
 * (anchors, one-offs and occurrences already made).
 */

// ---- Date helpers (Monday-start weeks, all local-time) ----

function monthFirstDay(ms: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), 1).getTime();
}

function monthLastDay(ms: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth() + 1, 0).getTime();
}

function addMonths(ms: number, n: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth() + n, 1).getTime();
}

/** Monday=0 .. Sunday=6 offset of the day `ms` falls in. */
function mondayOffset(ms: number): number {
  const js = new Date(ms).getDay(); // 0=Sun..6=Sat
  return (js + 6) % 7;
}

function weekStart(ms: number): number {
  return addDaysMs(startOfDayMs(ms), -mondayOffset(ms));
}

function weekEnd(ms: number): number {
  return addDaysMs(weekStart(ms), 6);
}

function isSameDay(a: number, b: number): boolean {
  return startOfDayMs(a) === startOfDayMs(b);
}

function minutesToClock(minutes: number): string {
  const h = Math.floor(minutes / 60) % 24;
  const m = minutes % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
}

interface TimedLike {
  startTimeMinutes: number | null;
  endTimeMinutes: number | null;
  dueDate: number | null;
}

function timeLabel(occ: TimedLike): string {
  if (occ.startTimeMinutes != null) {
    return occ.endTimeMinutes != null
      ? `${minutesToClock(occ.startTimeMinutes)}–${minutesToClock(occ.endTimeMinutes)}`
      : minutesToClock(occ.startTimeMinutes);
  }
  if (occ.dueDate != null) return "Due";
  return "Anytime";
}

function formatMonthHeading(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { month: "long", year: "numeric" });
}

function formatWeekHeading(ms: number): string {
  const s = weekStart(ms);
  const e = weekEnd(ms);
  const sameMonth = new Date(s).getMonth() === new Date(e).getMonth();
  const startFmt = new Date(s).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  const endFmt = new Date(e).toLocaleDateString(undefined, sameMonth ? { day: "numeric" } : { month: "short", day: "numeric" });
  const year = new Date(e).getFullYear();
  return `${startFmt} – ${endFmt}, ${year}`;
}

function formatDayHeading(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric", year: "numeric" });
}

function formatShortDay(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { weekday: "short", day: "numeric" });
}

const WEEKDAY_LABELS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** The fetch range for whichever granularity is on screen — bounds the
 *  recurrence expansion so an endless series never gets walked past what's
 *  actually visible. */
function visibleRange(granularity: CalendarGranularity, selectedDate: number): { start: number; end: number } {
  if (granularity === "month") {
    return { start: weekStart(monthFirstDay(selectedDate)), end: weekEnd(monthLastDay(selectedDate)) };
  }
  if (granularity === "week") {
    return { start: weekStart(selectedDate), end: weekEnd(selectedDate) };
  }
  return { start: startOfDayMs(selectedDate), end: startOfDayMs(selectedDate) };
}

// Up-next looks ahead independently of whatever range is on screen.
const UP_NEXT_LOOKAHEAD_DAYS = 60;

const GRANULARITIES: [CalendarGranularity, string][] = [
  ["month", "Month"],
  ["week", "Week"],
  ["day", "Day"],
];

/** A task's occurrence; the whole of it opens the task (for a made-up
 *  occurrence, the series' first row). */
function entry(occ: CalendarOccurrence, compact: boolean): string {
  const href = escapeHtml(formatAddress({ view: "calendar", item: occ.taskId }));
  const done = occ.done ? " is-done" : "";
  if (compact) {
    return `<a class="cal-entry${done}" href="${href}" title="${escapeHtml(occ.title)}">${occ.startTimeMinutes != null ? `<time>${escapeHtml(minutesToClock(occ.startTimeMinutes))}</time> ` : ""}${escapeHtml(occ.title)}</a>`;
  }
  return `<tr><td class="cal-time">${escapeHtml(timeLabel(occ))}</td><td><a href="${href}"${occ.done ? ` class="is-done"` : ""}>${escapeHtml(occ.title)}</a>${occ.isVirtual ? ` <span class="ui-note">· repeats</span>` : ""}</td><td class="ui-note">${occ.done ? "Done" : ""}</td><td class="ui-note ui-hide-narrow cal-notes">${escapeHtml(occ.notes ?? "")}</td></tr>`;
}

/** The day a new event starts with. In the month and week views the selected
 *  date is only where the view is, so today is the better guess while it is on
 *  screen. */
function newEventDay(): number {
  const s = calendarAtom.get();
  const today = startOfDayMs(Date.now());
  const { start, end } = visibleRange(s.granularity, s.selectedDate);
  return today >= start && today <= end ? today : startOfDayMs(s.selectedDate);
}

function renderMonth(selectedDate: number, byDay: Map<number, CalendarOccurrence[]>): string {
  const gridStart = weekStart(monthFirstDay(selectedDate));
  const gridEnd = weekEnd(monthLastDay(selectedDate));
  const month = new Date(selectedDate).getMonth();
  const today = startOfDayMs(Date.now());
  const cells: string[] = [];
  for (let day = gridStart; day <= gridEnd; day = addDaysMs(day, 1)) {
    const occs = byDay.get(day) ?? [];
    const shown = occs.slice(0, 3);
    const more = occs.length - shown.length;
    const classes = ["cal-cell", new Date(day).getMonth() === month ? "" : "is-other", day === today ? "is-today" : ""].filter(Boolean).join(" ");
    cells.push(`<div class="${classes}" role="gridcell">
      <button type="button" class="cal-day" data-cal-day="${day}" aria-label="${escapeHtml(formatDayHeading(day))}${occs.length ? `, ${occs.length} task${occs.length === 1 ? "" : "s"}` : ""}">${new Date(day).getDate()}</button>
      ${shown.map((o) => entry(o, true)).join("")}
      ${more > 0 ? `<button type="button" class="cal-more" data-cal-day="${day}">${more} more</button>` : ""}
    </div>`);
  }
  return `<div class="cal-month" role="grid" aria-label="${escapeHtml(formatMonthHeading(selectedDate))}">
    ${WEEKDAY_LABELS.map((w) => `<div class="cal-weekday" role="columnheader">${w}</div>`).join("")}
    ${cells.join("")}
  </div>`;
}

function renderWeek(selectedDate: number, byDay: Map<number, CalendarOccurrence[]>): string {
  const start = weekStart(selectedDate);
  const today = startOfDayMs(Date.now());
  const columns: string[] = [];
  for (let i = 0; i < 7; i++) {
    const day = addDaysMs(start, i);
    const occs = byDay.get(day) ?? [];
    columns.push(`<div class="cal-cell${day === today ? " is-today" : ""}">
      <button type="button" class="cal-day" data-cal-day="${day}">${escapeHtml(formatShortDay(day))}</button>
      ${occs.length ? occs.map((o) => entry(o, true)).join("") : `<span class="ui-note">–</span>`}
    </div>`);
  }
  return `<div class="cal-week">${columns.join("")}</div>`;
}

function renderDay(selectedDate: number, byDay: Map<number, CalendarOccurrence[]>): string {
  const occs = byDay.get(startOfDayMs(selectedDate)) ?? [];
  if (!occs.length) return emptyList("Nothing on this day", "Add an event with New event, or plan tasks on the phone.");
  return `<table class="ui-table cal-day-list"><thead><tr><th scope="col">Time</th><th scope="col">Task</th><th scope="col"><span class="sr-only">State</span></th><th scope="col" class="ui-hide-narrow">Notes</th></tr></thead><tbody>${occs.map((o) => entry(o, false)).join("")}</tbody></table>`;
}

function renderUpNext(): string {
  const s = calendarAtom.get();
  const next = s.upNext[0];
  let body: string;
  if (s.upNextStatus === "loading") body = `<p class="ui-note">Looking…</p>`;
  else if (s.upNextStatus === "error") body = `<p class="ui-note">Could not look ahead.</p>`;
  else if (!next) body = `<p class="ui-note">Nothing with a time in the next ${UP_NEXT_LOOKAHEAD_DAYS} days.</p>`;
  else {
    const day = startOfDayMs(next.date);
    body = `<a class="cal-next" href="${escapeHtml(formatAddress({ view: "calendar", item: next.id }))}"><strong>${escapeHtml(next.title)}</strong><span>${escapeHtml(isSameDay(day, Date.now()) ? "Today" : formatShortDay(day))} · ${escapeHtml(timeLabel(next))}</span>${next.notes ? `<span class="ui-note">${escapeHtml(next.notes)}</span>` : ""}</a>`;
  }
  return `<h2>Up next</h2>${body}`;
}

export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) {
    // Going back shows the day it was saved on.
    return mountTaskPage(root, item, newEventDay(), (day) => calendarAtom.set({ ...calendarAtom.get(), selectedDate: day }));
  }
  const view = el(`
    <div class="ui-page">
      <header class="ui-head">
        <h1>Calendar</h1>
        ${button({ label: "New event", kind: "main", action: "event-new" })}
      </header>
      <div class="cal-bar">
        <div class="ui-actions">
          ${button({ label: "Previous", data: { "cal-nav": "prev" } })}${button({ label: "Today", data: { "cal-nav": "today" } })}${button({ label: "Next", data: { "cal-nav": "next" } })}
        </div>
        <h2 data-slot="heading" aria-live="polite"></h2>
        <div class="ui-switch" role="group" aria-label="Show">
          ${GRANULARITIES.map(([g, words]) => `<button type="button" data-cal-granularity="${g}">${words}</button>`).join("")}
        </div>
      </div>
      <div data-slot="problem"></div>
      <div class="cal-body">
        <div class="cal-grid" data-slot="grid"></div>
        <aside class="cal-side" data-slot="upnext"></aside>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;

  function render(): void {
    const s = calendarAtom.get();
    slot("problem").innerHTML = s.status === "error" ? problem(s.message) : "";
    slot("heading").textContent =
      s.granularity === "month" ? formatMonthHeading(s.selectedDate) : s.granularity === "week" ? formatWeekHeading(s.selectedDate) : formatDayHeading(s.selectedDate);
    for (const b of view.querySelectorAll<HTMLElement>("[data-cal-granularity]")) b.setAttribute("aria-pressed", String(b.dataset.calGranularity === s.granularity));

    const { start, end } = visibleRange(s.granularity, s.selectedDate);
    const byDay = new Map<number, CalendarOccurrence[]>();
    for (const occ of buildOccurrences(s.tasks, start, end)) {
      const list = byDay.get(occ.date);
      if (list) list.push(occ);
      else byDay.set(occ.date, [occ]);
    }
    for (const list of byDay.values()) list.sort((a, b) => (a.startTimeMinutes ?? -1) - (b.startTimeMinutes ?? -1));

    slot("grid").innerHTML =
      s.granularity === "month" ? renderMonth(s.selectedDate, byDay) : s.granularity === "week" ? renderWeek(s.selectedDate, byDay) : renderDay(s.selectedDate, byDay);
    slot("upnext").innerHTML = renderUpNext();
  }

  // ---- Data ----

  let closed = false;
  function loadRange(): void {
    const s = calendarAtom.get();
    const { start, end } = visibleRange(s.granularity, s.selectedDate);
    calendarAtom.set({ ...s, status: "loading" });
    api
      .listTasksRange({ start, end })
      .then((res) => {
        if (closed) return;
        if (res.success && res.data) calendarAtom.set({ ...calendarAtom.get(), tasks: res.data, status: "idle", message: "" });
        else calendarAtom.set({ ...calendarAtom.get(), status: "error", message: `Could not load the tasks: ${res.error ?? "no answer"}` });
      })
      .catch((e) => !closed && calendarAtom.set({ ...calendarAtom.get(), status: "error", message: `Could not load the tasks: ${errorText(e)}` }));
  }

  function loadUpNext(): void {
    const today = startOfDayMs(Date.now());
    const end = addDaysMs(today, UP_NEXT_LOOKAHEAD_DAYS);
    calendarAtom.set({ ...calendarAtom.get(), upNextStatus: "loading" });
    api
      .listTasksRange({ start: today, end })
      .then((res) => {
        if (closed) return;
        if (!res.success || !res.data) {
          calendarAtom.set({ ...calendarAtom.get(), upNextStatus: "error" });
          return;
        }
        const now = Date.now();
        const next = buildOccurrences(res.data, today, end)
          .filter((o) => !o.done && o.startTimeMinutes != null)
          .map((o) => ({ occ: o, at: o.date + (o.startTimeMinutes as number) * 60_000 }))
          .filter((c) => c.at >= now)
          .sort((a, b) => a.at - b.at)[0];
        const upNext: CalendarTask[] = next
          ? [
              {
                // The row it came from, so it opens the task.
                id: next.occ.taskId,
                date: next.occ.date,
                title: next.occ.title,
                done: 0,
                taskStatus: null,
                dueDate: next.occ.dueDate,
                dueTimeMinutes: null,
                startTimeMinutes: next.occ.startTimeMinutes,
                endTimeMinutes: next.occ.endTimeMinutes,
                notes: next.occ.notes,
                recurrence: null,
                seriesId: next.occ.seriesId,
                createdAt: 0,
                updatedAt: 0,
              },
            ]
          : [];
        calendarAtom.set({ ...calendarAtom.get(), upNext, upNextStatus: "idle" });
      })
      .catch(() => !closed && calendarAtom.set({ ...calendarAtom.get(), upNextStatus: "error" }));
  }

  // ---- Interaction ----

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    if (target.closest("[data-action='event-new']")) {
      goTo("calendar", NEW_ITEM);
      return;
    }
    const nav = target.closest<HTMLElement>("[data-cal-nav]")?.dataset.calNav;
    if (nav) {
      const s = calendarAtom.get();
      const dir = nav === "prev" ? -1 : 1;
      const selectedDate =
        nav === "today" ? Date.now() : s.granularity === "month" ? addMonths(s.selectedDate, dir) : addDaysMs(s.selectedDate, dir * (s.granularity === "week" ? 7 : 1));
      calendarAtom.set({ ...s, selectedDate });
      loadRange();
      return;
    }
    const granularity = target.closest<HTMLElement>("[data-cal-granularity]")?.dataset.calGranularity;
    if (granularity) {
      calendarAtom.set({ ...calendarAtom.get(), granularity: granularity as CalendarGranularity });
      loadRange();
      return;
    }
    // A day's number, or its "more", shows that day.
    const day = target.closest<HTMLElement>("[data-cal-day]")?.dataset.calDay;
    if (day) {
      calendarAtom.set({ ...calendarAtom.get(), granularity: "day", selectedDate: Number(day) });
      loadRange();
    }
  });

  render();
  loadRange();
  loadUpNext();
  const unsub = calendarAtom.subscribe(render);
  return () => {
    closed = true;
    unsub();
  };
}
