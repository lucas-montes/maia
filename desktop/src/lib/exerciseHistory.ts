import type { DoneSet, TrainedWorkout } from "./api";

/* What the sets done in an exercise say about it, apart from how it is drawn. */

/** What counts in an exercise: the most weight, or without weights the longest
 *  distance or time, or else the most repetitions. */
export type Measure = "weight" | "distance" | "time" | "reps";

export function measureOf(workouts: TrainedWorkout[]): Measure {
  const sets = workouts.flatMap((w) => w.sets);
  if (sets.some((s) => s.weightKg && s.reps)) return "weight";
  if (sets.some((s) => s.meters)) return "distance";
  if (sets.some((s) => s.minutes)) return "time";
  return "reps";
}

/** Null for a set that says nothing about this measure. A weight that was never
 *  lifted is not one. */
export function setValue(set: DoneSet, measure: Measure): number | null {
  const value = { weight: set.reps ? set.weightKg : null, distance: set.meters, time: set.minutes, reps: set.reps }[measure];
  return value || null;
}

/** The best of these sets; of two with the same weight, the one with more repetitions. */
export function bestSet(sets: DoneSet[], measure: Measure): DoneSet | null {
  let best: DoneSet | null = null;
  for (const set of sets) {
    const value = setValue(set, measure);
    if (value === null) continue;
    const before = best && (setValue(best, measure) as number);
    if (before === null || value > before || (value === before && (set.reps ?? 0) > (best?.reps ?? 0))) best = set;
  }
  return best;
}

export interface Best {
  set: DoneSet;
  date: number;
}

/** The best set ever, on the day it was first done. */
export function bestEver(workouts: TrainedWorkout[], measure: Measure): Best | null {
  const best = bestSet(workouts.flatMap((w) => w.sets), measure);
  const first = best && [...workouts].reverse().find((w) => w.sets.some((s) => setValue(s, measure) === setValue(best, measure) && s.reps === best.reps));
  return best && first ? { set: best, date: first.date } : null;
}

export interface Point extends Best {
  value: number;
}

/** The best set of each workout between two moments, oldest first. */
export function progress(workouts: TrainedWorkout[], measure: Measure, from: number, to: number): Point[] {
  return workouts
    .filter((w) => w.date >= from && w.date <= to)
    .flatMap((w) => {
      const set = bestSet(w.sets, measure);
      return set ? [{ set, date: w.date, value: setValue(set, measure) as number }] : [];
    })
    .reverse();
}

/** Local midnight six months before `now`. */
export function sixMonthsBefore(now: Date): number {
  // The 31st of a month without one is its last day.
  const last = new Date(now.getFullYear(), now.getMonth() - 5, 0).getDate();
  return new Date(now.getFullYear(), now.getMonth() - 6, Math.min(now.getDate(), last)).getTime();
}

const number = (n: number, digits = 2): string => n.toLocaleString(undefined, { maximumFractionDigits: digits });

export function valueText(value: number, measure: Measure): string {
  if (measure === "weight") return `${number(value)} kg`;
  if (measure === "distance") return Math.abs(value) < 1000 ? `${number(value, 0)} m` : `${number(value / 1000)} km`;
  if (measure === "time") return `${number(value)} min`;
  return `${number(value)} ${Math.abs(value) === 1 ? "rep" : "reps"}`;
}

/** A set in words: "85 kg × 5", "8.2 km in 45 min", "11 reps". */
export function setText(set: DoneSet): string {
  if (set.reps !== null && set.weightKg) return `${valueText(set.weightKg, "weight")} × ${set.reps}`;
  if (set.meters) return valueText(set.meters, "distance") + (set.minutes ? ` in ${valueText(set.minutes, "time")}` : "");
  if (set.minutes) return valueText(set.minutes, "time");
  return valueText(set.reps ?? 0, "reps");
}

/** A set in a table whose heading has the units: "85 × 5". */
export function shortSetText(set: DoneSet, measure: Measure): string {
  return measure === "weight" && set.weightKg && set.reps !== null ? `${number(set.weightKg)} × ${set.reps}` : setText(set);
}

/** How much the value changed, with its sign; "No change" when it did not. */
export function changeText(points: Point[], measure: Measure): string {
  const change = points[points.length - 1].value - points[0].value;
  if (change === 0) return "No change";
  return `${change > 0 ? "+" : "−"}${valueText(Math.abs(change), measure)}`;
}

export function volumeKg(sets: DoneSet[]): number {
  return sets.reduce((sum, s) => sum + (s.reps ?? 0) * (s.weightKg ?? 0), 0);
}

/** The catalogue's lists: JSON, or a plain text as its only entry. */
export function textList(json: string | null): string[] {
  if (!json) return [];
  try {
    const list: unknown = JSON.parse(json);
    if (Array.isArray(list)) return list.filter((s): s is string => typeof s === "string" && s.trim() !== "");
  } catch {
    // Written by hand.
  }
  return [json];
}

export interface Question {
  question: string;
  answer: string[];
}

/** The catalogue's questions. Its text breaks the line around the exercise's
 *  name ("Can beginners do the⏎Bench Press⏎?") and starts with a heading. */
export function questions(faqs: string | null, name: string): Question[] {
  const lines = (faqs ?? "").split("\n").map((l) => l.trim()).filter(Boolean);
  if (lines[0] === name && lines[1] === "FAQs") lines.splice(0, 2);
  const found: Question[] = [];
  for (let i = 0; i < lines.length; i++) {
    const broken = lines[i + 1] === name && lines[i + 2] === "?";
    if (broken || lines[i].endsWith("?")) {
      found.push({ question: broken ? `${lines[i]} ${name}?` : lines[i], answer: [] });
      if (broken) i += 2;
    } else if (found.length) found[found.length - 1].answer.push(lines[i]);
    else found.push({ question: "", answer: [lines[i]] });
  }
  return found;
}
