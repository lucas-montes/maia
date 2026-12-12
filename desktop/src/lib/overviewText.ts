import type { CalendarOccurrence } from "./recurrence";

/* What the Overview says about its numbers, apart from how it is drawn. */

/** A local `YYYY-MM-DD` as a date, at noon so no time zone moves it. */
export function dayDate(day: string): Date {
  return new Date(`${day}T12:00:00`);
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
