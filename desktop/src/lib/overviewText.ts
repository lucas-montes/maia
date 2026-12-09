import type { Overview } from "./api";
import type { CalendarOccurrence } from "./recurrence";

/* What the Overview says about its numbers, apart from how it is drawn. */

/** A local `YYYY-MM-DD` as a date, at noon so no time zone moves it. */
export function dayDate(day: string): Date {
  return new Date(`${day}T12:00:00`);
}

const whole = (n: number): string => Math.round(n).toLocaleString();

/** How a month's spending compares with the one before, on the same day. */
export function spendingComparison({ month, current, previous }: Overview["spending"], locale?: string): string {
  if (!current.length || !previous.length) return "";
  const now = current[current.length - 1];
  // A month that ran longer than the one before is compared with all of it.
  const before = previous[Math.min(current.length, previous.length) - 1];
  const name = new Date(dayDate(month).getFullYear(), dayDate(month).getMonth() - 1, 1).toLocaleDateString(locale, { month: "long" });
  const complete = current.length >= daysIn(month);
  const than = complete ? `in ${name}` : `by the same day in ${name}`;
  const difference = Math.round(now) - Math.round(before);
  if (difference === 0) return `The same as ${than}`;
  return `${Math.abs(difference).toLocaleString(locale)} ${difference > 0 ? "more" : "less"} than ${than}`;
}

function daysIn(month: string): number {
  const d = dayDate(month);
  return new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
}

export function notEstimated(weeks: Overview["training"]): string {
  const n = weeks.reduce((sum, w) => sum + w.notEstimated, 0);
  return n ? `${whole(n)} workout${n === 1 ? " is" : "s are"} missing here in whole or in part: an exercise has no intensity set, or the workout has no time.` : "";
}

function clock(minutes: number): string {
  return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}

export function taskTime(t: Pick<CalendarOccurrence, "startTimeMinutes" | "endTimeMinutes">): string {
  if (t.startTimeMinutes === null) return "Any time";
  return t.endTimeMinutes === null ? clock(t.startTimeMinutes) : `${clock(t.startTimeMinutes)}–${clock(t.endTimeMinutes)}`;
}

/** Today's tasks: by time, then those without one; the done ones last. */
export function inOrder(tasks: CalendarOccurrence[]): CalendarOccurrence[] {
  const at = (t: CalendarOccurrence): number => t.startTimeMinutes ?? 24 * 60;
  return [...tasks].sort((a, b) => Number(a.done) - Number(b.done) || at(a) - at(b) || a.title.localeCompare(b.title));
}

/** The usual week: the average of the past ones with a workout in them. */
export function usualWeek(weeks: Overview["training"], pick: (w: Overview["training"][number]) => number): number | null {
  const past = weeks.slice(0, -1).filter((w) => w.workouts > 0);
  return past.length ? past.reduce((sum, w) => sum + pick(w), 0) / past.length : null;
}
