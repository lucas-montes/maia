import type { Nutrients, Timeline, TimelineDay } from "./api";

/* The Overview's days (`maia_read::energy`): days up to 92 of them, weeks from
   Monday past that, and what the readout says about one of them. */

/** Past this many days the chart shows weeks. */
export const DAYS_BY_DAY = 92;

export interface Point {
  /** `YYYY-MM-DD`, its first and last day. */
  first: string;
  last: string;
  days: number;
  /** Days with something eaten logged. */
  logged: number;
  /** A logged day on average; null for a gap. */
  eaten: Nutrients | null;
  /** The last day's. */
  intakeTrend: number | null;
  /** The last weigh-in in it. */
  weightKg: number | null;
  weightTrend: number | null;
  tdee: number;
  /** The last one there is in it. */
  observedTdee: number | null;
  workouts: TimelineDay["workouts"];
  spent: number;
}

/** Local midnight of a `YYYY-MM-DD` day. */
export function dayStart(day: string): Date {
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d);
}

const isoOf = (d: Date): string => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

/** Its Monday. */
export function mondayOf(day: string): string {
  const d = dayStart(day);
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
  return isoOf(d);
}

const lastOf = <T>(list: T[], pick: (x: T) => number | null): number | null => {
  for (let i = list.length - 1; i >= 0; i--) {
    const v = pick(list[i]);
    if (v !== null) return v;
  }
  return null;
};

function point(days: TimelineDay[]): Point {
  const logged = days.filter((d) => d.eaten).map((d) => d.eaten!);
  const mean = (pick: (n: Nutrients) => number): number => logged.reduce((s, n) => s + pick(n), 0) / logged.length;
  const last = days[days.length - 1];
  return {
    first: days[0].day,
    last: last.day,
    days: days.length,
    logged: logged.length,
    eaten: logged.length ? { calories: mean((n) => n.calories), protein: mean((n) => n.protein), carbs: mean((n) => n.carbs), fat: mean((n) => n.fat) } : null,
    intakeTrend: last.intakeTrend,
    weightKg: lastOf(days, (d) => d.weightKg),
    weightTrend: last.weightTrend,
    tdee: days.reduce((s, d) => s + d.tdee, 0) / days.length,
    observedTdee: lastOf(days, (d) => d.observedTdee),
    workouts: days.flatMap((d) => d.workouts),
    spent: days.reduce((s, d) => s + d.spent, 0),
  };
}

/** The days to draw, by day or, past 92 days, by week. */
export function points(t: Timeline): { by: "day" | "week"; points: Point[] } {
  if (t.days.length <= DAYS_BY_DAY) return { by: "day", points: t.days.map((d) => point([d])) };
  const weeks: TimelineDay[][] = [];
  for (const d of t.days) {
    const open = weeks[weeks.length - 1];
    if (open && mondayOf(open[0].day) === mondayOf(d.day)) open.push(d);
    else weeks.push([d]);
  }
  return { by: "week", points: weeks.map(point) };
}

/** The share of a day's calories from protein, carbs and fat (4, 4, 9 kcal a
 *  gram), in percent; null for a gap. */
export function macroShares(n: Nutrients | null): { protein: number; carbs: number; fat: number } | null {
  if (!n) return null;
  const [p, c, f] = [n.protein * 4, n.carbs * 4, n.fat * 9];
  const total = p + c + f;
  return total > 0 ? { protein: (p / total) * 100, carbs: (c / total) * 100, fat: (f / total) * 100 } : null;
}

/** The point the readout shows before anything is pointed at: the last whole
 *  day, as today is not over, unless today is all there is. */
export function restingPoint(list: Point[], today: string): number {
  if (!list.length) return -1;
  const i = list.length - 1;
  return list[i].last === today && list[i].days === 1 && i > 0 ? i - 1 : i;
}

const whole = (n: number): string => Math.round(n).toLocaleString();

/** "34 years, male, 181 cm, light activity (× 1.375)", and what was assumed. */
export function basisWords(b: Timeline["basis"]): string {
  const level = b.activityLevel.replace(/([A-Z])/g, " $1").toLowerCase();
  const how = b.formula === "katchMcArdle" ? "Katch–McArdle, from body fat" : `${b.age} years, ${b.sex}, ${whole(b.heightCm)} cm`;
  const assumed = b.assumed.length ? ` Not set yet, so the phone's defaults are used for: ${b.assumed.join(", ")}.` : "";
  const source = b.fromPhone ? "From the phone" : "The phone has not sent its profile yet, so these are its defaults";
  return `TDEE by formula is BMR × your activity level, as the phone works it out. ${source}: ${how}, ${level} activity (× ${b.activityFactor}). Workouts are already part of the activity level, so their burn is shown on its own and not added.${assumed}`;
}
