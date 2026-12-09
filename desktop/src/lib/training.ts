import type { BodyMetric, DoneSet, ExerciseSet, TemplateSet, WorkoutRow } from "./api";

/* Words and shapes for the Body pages: Workouts, Templates and Weight. Days are
   local, from midnight, like the phone's. */

const DAY = 86_400_000;

/** Local midnight of the Monday of `ms`'s week. */
export function mondayOf(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
  return d.getTime();
}

function addDays(ms: number, n: number): number {
  const d = new Date(ms);
  d.setDate(d.getDate() + n);
  return d.getTime();
}

function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}

/** "7 Dec", with the year when it is not this one. */
export function shortDate(ms: number, now = Date.now()): string {
  const d = new Date(ms);
  const year = d.getFullYear() !== new Date(now).getFullYear();
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", ...(year ? { year: "numeric" } : {}) });
}

/** "Mon 7 Dec", with the year when it is not this one. */
export function dayDate(ms: number, now = Date.now()): string {
  const d = new Date(ms);
  const year = d.getFullYear() !== new Date(now).getFullYear();
  return d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short", ...(year ? { year: "numeric" } : {}) });
}

// ---- Workouts ----

/** Start to finish, else the time of its cardio; null when neither is known. */
export function minutesOf(w: Pick<WorkoutRow, "startedAt" | "completedAt" | "cardioMinutes">): number | null {
  if (w.startedAt !== null && w.completedAt !== null && w.completedAt > w.startedAt) return (w.completedAt - w.startedAt) / 60_000;
  return w.cardioMinutes > 0 ? w.cardioMinutes : null;
}

/** "45 min", "1 h 12 min". */
export function durationText(minutes: number | null): string {
  if (minutes === null) return "";
  const m = Math.round(minutes);
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
}

export const kgText = (kg: number): string => `${Math.round(kg).toLocaleString()} kg`;
export const kmText = (meters: number): string => `${(meters / 1000).toLocaleString(undefined, { maximumFractionDigits: 1 })} km`;

/** What a workout moved: its volume, else its distance. */
export function amountText(w: Pick<WorkoutRow, "volumeKg" | "meters">): string {
  if (w.volumeKg > 0) return kgText(w.volumeKg);
  return w.meters > 0 ? kmText(w.meters) : "";
}

/** "18 of 19", or "19" when all were done. */
export function setsText(w: Pick<WorkoutRow, "sets" | "setsDone">): string {
  return w.setsDone === w.sets ? String(w.sets) : `${w.setsDone} of ${w.sets}`;
}

/** Nothing done and not finished, or finished with sets left: the phone may
 *  still be on it, or it was left. */
export function unfinished(w: Pick<WorkoutRow, "completedAt" | "sets" | "setsDone">): boolean {
  return w.completedAt === null && w.sets > 0;
}

export interface WeekTotal {
  workouts: number;
  volumeKg: number;
  kcal: number;
}

/** Each week's workouts, volume and calories, by its Monday. */
export function weekTotals(rows: WorkoutRow[]): Map<number, WeekTotal> {
  const weeks = new Map<number, WeekTotal>();
  for (const w of rows) {
    const key = mondayOf(w.date);
    const t = weeks.get(key) ?? { workouts: 0, volumeKg: 0, kcal: 0 };
    t.workouts += 1;
    t.volumeKg += w.volumeKg;
    t.kcal += w.kcal ?? 0;
    weeks.set(key, t);
  }
  return weeks;
}

/** "This week", "Last week", "Week of 30 Nov". */
export function weekTitle(monday: number, now = Date.now()): string {
  const current = mondayOf(now);
  if (monday === current) return "This week";
  if (monday === addDays(current, -7)) return "Last week";
  return `Week of ${shortDate(monday, now)}`;
}

/** "3 workouts · 23,400 kg · 1,210 kcal" */
export function weekText(t: WeekTotal): string {
  return [`${t.workouts} workout${t.workouts === 1 ? "" : "s"}`, t.volumeKg > 0 ? kgText(t.volumeKg) : "", t.kcal > 0 ? `${Math.round(t.kcal).toLocaleString()} kcal` : ""].filter(Boolean).join(" · ");
}

// ---- The calendar of training days ----

/** none: nothing that day; 1..3: how much was lifted, against the heaviest day;
 *  cardio: only distance or time. */
export type DayLevel = "none" | 1 | 2 | 3 | "cardio";

export interface CalendarDay {
  date: number;
  /** After today: not drawn. */
  future: boolean;
  level: DayLevel;
  workouts: WorkoutRow[];
}

export interface TrainingCalendar {
  /** Oldest first; each has its seven days, Monday first. */
  weeks: { monday: number; days: CalendarDay[] }[];
  workouts: number;
  /** Mondays of past weeks without a workout. */
  emptyWeeks: number[];
  /** The average of the past weeks that had training; null when none did. */
  usual: { volumeKg: number; kcal: number } | null;
}

export const CALENDAR_WEEKS = 26;

export function trainingCalendar(rows: WorkoutRow[], now = Date.now(), count = CALENDAR_WEEKS): TrainingCalendar {
  const first = addDays(mondayOf(now), -7 * (count - 1));
  const byDay = new Map<string, WorkoutRow[]>();
  for (const w of rows) {
    if (w.date < first) continue;
    const key = dayKey(w.date);
    byDay.set(key, [...(byDay.get(key) ?? []), w]);
  }
  const volume = (list: WorkoutRow[]): number => list.reduce((sum, w) => sum + w.volumeKg, 0);
  const heaviest = Math.max(0, ...[...byDay.values()].map(volume));
  const today = new Date(now).setHours(0, 0, 0, 0);
  const weeks = Array.from({ length: count }, (_, i) => {
    const monday = addDays(first, 7 * i);
    const days = Array.from({ length: 7 }, (_, d): CalendarDay => {
      const date = addDays(monday, d);
      const list = byDay.get(dayKey(date)) ?? [];
      const kg = volume(list);
      const level: DayLevel = !list.length ? "none" : kg <= 0 ? (list.some((w) => w.meters > 0 || w.cardioMinutes > 0) ? "cardio" : 1) : kg > heaviest * 0.85 ? 3 : kg > heaviest * 0.55 ? 2 : 1;
      return { date, future: date > today, level, workouts: list };
    });
    return { monday, days };
  });
  const totals = weekTotals(rows);
  const past = weeks.slice(0, -1);
  const trained = past.map((w) => totals.get(w.monday)).filter((t): t is WeekTotal => t !== undefined);
  return {
    weeks,
    workouts: weeks.reduce((n, w) => n + w.days.reduce((m, d) => m + d.workouts.length, 0), 0),
    emptyWeeks: past.filter((w) => !totals.has(w.monday)).map((w) => w.monday),
    usual: trained.length ? { volumeKg: trained.reduce((s, t) => s + t.volumeKg, 0) / trained.length, kcal: trained.reduce((s, t) => s + t.kcal, 0) / trained.length } : null,
  };
}

// ---- Sets ----

const num = (n: number): string => n.toLocaleString(undefined, { maximumFractionDigits: 2 });

/** "80 kg × 6", "12 reps", "30 min · 5 km"; empty when there is nothing. */
export function plannedText(s: { reps: number | null; weightKg: number | null; durationMinutes: number | null; distanceMeters: number | null }): string {
  return setWords(s.reps, s.weightKg, s.durationMinutes, s.distanceMeters);
}

export function doneText(s: ExerciseSet): string {
  return setWords(s.actualReps, s.actualWeightKg, s.actualDurationMinutes, s.actualDistanceMeters);
}

export function lastText(s: DoneSet): string {
  return setWords(s.reps, s.weightKg, s.minutes, s.meters);
}

function setWords(reps: number | null, kg: number | null, minutes: number | null, meters: number | null): string {
  const cardio = [minutes ? durationText(minutes) : "", meters ? kmText(meters) : ""].filter(Boolean).join(" · ");
  if (cardio && reps === null) return cardio;
  if (reps === null) return kg ? `${num(kg)} kg` : "";
  return kg ? `${num(kg)} kg × ${reps}` : `${reps} rep${reps === 1 ? "" : "s"}`;
}

export function isDone(s: ExerciseSet): boolean {
  return s.actualReps !== null || s.actualDurationMinutes !== null || s.actualDistanceMeters !== null;
}

/** "2:30" */
export function restText(seconds: number | null): string {
  if (!seconds) return "";
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/** A template set with nothing planned in it still counts. */
export const isCardioSet = (s: TemplateSet): boolean => s.reps === null && (s.durationMinutes !== null || s.distanceMeters !== null);

// ---- Weight ----

export interface WeighIn {
  id: string;
  date: number;
  kg: number;
  /** The mean of the weigh-ins of the seven days ending on this one's. */
  average: number;
  /** Against the weigh-in before; null for the first. */
  change: number | null;
}

/** The weigh-ins with a weight, oldest first. */
export function weighIns(metrics: BodyMetric[]): WeighIn[] {
  const rows = metrics.filter((m): m is BodyMetric & { weightKg: number } => m.weightKg !== null).sort((a, b) => a.date - b.date || a.id.localeCompare(b.id));
  let from = 0;
  let sum = 0;
  return rows.map((m, i) => {
    sum += m.weightKg;
    const start = addDays(new Date(m.date).setHours(0, 0, 0, 0), -6);
    while (rows[from].date < start) sum -= rows[from++].weightKg;
    return { id: m.id, date: m.date, kg: m.weightKg, average: sum / (i - from + 1), change: i ? m.weightKg - rows[i - 1].weightKg : null };
  });
}

/** The newest weigh-in on or before `ms`. */
export function weighInAt(list: WeighIn[], ms: number): WeighIn | null {
  let found: WeighIn | null = null;
  for (const w of list) if (w.date <= ms) found = w;
  return found;
}

/** "+0.4 kg", "−1.2 kg", "±0 kg". */
export function changeText(kg: number): string {
  const r = Math.round(kg * 10) / 10;
  return `${r > 0 ? "+" : r < 0 ? "−" : "±"}${Math.abs(r).toLocaleString(undefined, { minimumFractionDigits: r ? 1 : 0, maximumFractionDigits: 1 })} kg`;
}

export const weightText = (kg: number): string => `${kg.toLocaleString(undefined, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} kg`;

export const DAY_MS = DAY;
