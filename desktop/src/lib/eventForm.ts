/** Reading the calendar's event form. An event is a task with a day. */

export interface EventFields {
  title: string;
  day: string;
  start: string;
  end: string;
  notes: string;
}

export interface NewEvent {
  title: string;
  /** Local midnight of the event's day, epoch ms. */
  date: number;
  startTimeMinutes: number | null;
  endTimeMinutes: number | null;
  notes: string | null;
}

export type EventErrors = Partial<Record<keyof EventFields, string>>;

/** "2026-12-09" to local midnight, or null when it is not a real day. */
export function parseDay(text: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text.trim());
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const date = new Date(y, mo - 1, d);
  // `Date` rolls 31 February over into March rather than refusing it.
  return date.getMonth() === mo - 1 && date.getDate() === d ? date.getTime() : null;
}

/** Local midnight to the value a date input takes. */
export function dayValue(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** "9:30" or "09:30" to minutes since midnight, or null. */
export function parseClock(text: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(text.trim());
  if (!m) return null;
  const [h, min] = [Number(m[1]), Number(m[2])];
  return h < 24 && min < 60 ? h * 60 + min : null;
}

/** The event the form describes, or what is wrong with it, per field. */
export function readEvent(f: EventFields): { event: NewEvent } | { errors: EventErrors } {
  const errors: EventErrors = {};
  const title = f.title.trim();
  if (!title) errors.title = "Give the event a title";
  const date = parseDay(f.day);
  if (date == null) errors.day = "Enter a date";

  const start = parseClock(f.start);
  const end = parseClock(f.end);
  if (f.start.trim() && start == null) errors.start = "Use a time like 14:30";
  if (f.end.trim() && end == null) errors.end = "Use a time like 14:30";
  else if (end != null && !f.start.trim()) errors.start = "Add a start time too";
  // A task has one day, so an event cannot run past midnight.
  else if (start != null && end != null && end <= start) errors.end = "The end must be after the start";

  if (date == null || Object.keys(errors).length) return { errors };
  return { event: { title, date, startTimeMinutes: start, endTimeMinutes: end, notes: f.notes.trim() || null } };
}

/** Minutes since midnight to "09:30"; nothing for none. */
export function clockValue(minutes: number | null | undefined): string {
  if (minutes == null) return "";
  return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}
