import { api, type ExerciseRow } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { bestEver, measureOf, progress, setText, setValue, sixMonthsBefore } from "../lib/exerciseHistory";
import { mountListPage } from "../ui/listPage";
import { mountExercise } from "./exercise";

/** The trained ones first, latest first; then the rest of the catalogue by name. */
async function load(): Promise<ExerciseRow[]> {
  const res = await api.listTrainedExercises();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  const trained = res.data.filter((e) => e.workouts.length);
  trained.sort((a, b) => b.workouts[0].date - a.workouts[0].date);
  return [...trained, ...res.data.filter((e) => !e.workouts.length)];
}

/** "Biceps, Upper Arms" is two body parts. */
const parts = (text: string | null): string[] => (text ?? "").split(",").map((p) => p.trim()).filter(Boolean);

function choices(values: string[]): [string, string][] {
  return [...new Set(values)].sort((a, b) => a.localeCompare(b)).map((v) => [v, v]);
}

function lastTrained(e: ExerciseRow): string {
  if (!e.workouts.length) return "";
  const date = new Date(e.workouts[0].date);
  const thisYear = date.getFullYear() === new Date().getFullYear();
  return date.toLocaleDateString(undefined, thisYear ? { weekday: "short", day: "numeric", month: "short" } : { day: "numeric", month: "short", year: "numeric" });
}

/** The best set's weight, distance, time or repetitions, whichever the exercise counts. */
function bestValue(e: ExerciseRow): number | null {
  const measure = measureOf(e.workouts);
  const found = bestEver(e.workouts, measure);
  return found ? setValue(found.set, measure) : null;
}

function best(e: ExerciseRow): string {
  const found = bestEver(e.workouts, measureOf(e.workouts));
  return found ? escapeHtml(setText(found.set)) : "";
}

const WIDTH = 132;
const HEIGHT = 26;
const EDGE = 4;

/** The best set of each workout as a small line, placed by date. */
function trend(e: ExerciseRow): string {
  if (!e.workouts.length) return "";
  const now = new Date();
  const from = sixMonthsBefore(now);
  const points = progress(e.workouts, measureOf(e.workouts), from, now.getTime());
  if (!points.length) return "";
  const values = points.map((p) => p.value);
  const low = Math.min(...values);
  const range = Math.max(...values) - low;
  const at = points.map((p) => [
    EDGE + ((p.date - from) / (now.getTime() - from)) * (WIDTH - 2 * EDGE),
    range ? HEIGHT - EDGE - ((p.value - low) / range) * (HEIGHT - 2 * EDGE) : HEIGHT / 2,
  ]);
  const [x, y] = at[at.length - 1];
  return `<svg class="exercise-trend" width="${WIDTH}" height="${HEIGHT}" viewBox="0 0 ${WIDTH} ${HEIGHT}" aria-hidden="true"><polyline points="${at.map((p) => p.map((n) => n.toFixed(1)).join(",")).join(" ")}" /><circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="3" /></svg>`;
}

/** Exercises: what was trained, then the rest of the catalogue. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountExercise(root, item);
  return mountListPage<ExerciseRow>(root, {
    view: "exercises",
    title: "Exercises",
    noun: ["exercise", "exercises"],
    id: (e) => e.id,
    load,
    text: (e) => [e.name, e.bodyPart, e.equipment, e.primaryMuscle, e.secondaryMuscle].filter(Boolean).join(" "),
    columns: [
      { title: "Exercise", sort: (e) => e.name, cell: (e) => escapeHtml(e.name) },
      { title: "Body part", sort: (e) => e.bodyPart, cell: (e) => `<span class="ui-note">${escapeHtml(e.bodyPart ?? "")}</span>`, hide: "narrow" },
      { title: "Equipment", sort: (e) => e.equipment, cell: (e) => `<span class="ui-note">${escapeHtml(e.equipment ?? "")}</span>`, hide: "medium" },
      { title: "Best set", sort: (e) => bestValue(e), cell: best, number: true },
      { title: "Last 6 months", cell: trend, number: true, hide: "narrow" },
      { title: "Last trained", sort: (e) => e.workouts[0]?.date, cell: (e) => `<span class="ui-note">${escapeHtml(lastTrained(e))}</span>`, number: true },
    ],
    filters: [
      { name: "bodyPart", all: "All body parts", options: (rows) => choices(rows.flatMap((e) => parts(e.bodyPart))), match: (e, value) => parts(e.bodyPart).includes(value) },
      { name: "equipment", all: "All equipment", options: (rows) => choices(rows.flatMap((e) => parts(e.equipment))), match: (e, value) => parts(e.equipment).includes(value) },
    ],
    group: (e) => (e.workouts.length ? null : { key: "untrained", title: "Not trained yet" }),
    countNote: (rows) => `${rows.filter((e) => e.workouts.length).length.toLocaleString()} trained`,
    empty: { title: "No exercises yet", how: "The server adds its catalogue when it first starts, and the phone sends the ones you make." },
    create: null,
  });
}
