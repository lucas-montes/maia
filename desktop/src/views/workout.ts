import { formatAddress } from "../lib/address";
import { api, type ExerciseSet, type WorkoutDetail, type WorkoutExercise } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { doneText, durationText, isDone, kgText, kmText, plannedText, restText } from "../lib/training";
import { mountItemPage } from "../ui/itemPage";
import { emptyList } from "../ui/parts";

const time = (ms: number): string => new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

const volumeOf = (sets: ExerciseSet[]): number => sets.filter(isDone).reduce((sum, s) => sum + (s.actualReps ?? 0) * (s.actualWeightKg ?? 0), 0);

function figures(w: WorkoutDetail): string {
  const sets = w.exercises.flatMap((e) => e.sets);
  const done = sets.filter(isDone);
  const volume = volumeOf(sets);
  const meters = done.reduce((sum, s) => sum + (s.actualDistanceMeters ?? 0), 0);
  const minutes = w.startedAt !== null && w.completedAt !== null && w.completedAt > w.startedAt ? (w.completedAt - w.startedAt) / 60_000 : null;
  const figure = (label: string, value: string, note = ""): string => `<div><small>${escapeHtml(label)}</small><b>${escapeHtml(value)}</b>${note ? `<span class="ui-note">${escapeHtml(note)}</span>` : ""}</div>`;
  return `<div class="workout-figures">
    ${minutes !== null ? figure("Time", durationText(minutes), `${time(w.startedAt!)} to ${time(w.completedAt!)}`) : figure("Time", "Not timed", w.completedAt === null ? "Not finished" : "")}
    ${volume > 0 ? figure("Volume", kgText(volume)) : meters > 0 ? figure("Distance", kmText(meters)) : ""}
    ${figure("Burned", w.kcal === null ? "Not estimated" : `${Math.round(w.kcal).toLocaleString()} kcal`, w.kcal === null ? "An exercise has no MET, or the time or a body weight is missing" : "")}
    ${figure("Sets", done.length === sets.length ? String(sets.length) : `${done.length} of ${sets.length}`, done.length < sets.length ? `${sets.length - done.length} not done` : "")}
  </div>`;
}

function about(w: WorkoutDetail): string {
  const parts = [
    w.templateId && w.templateName ? `From the template <a href="${escapeHtml(formatAddress({ view: "templates", item: w.templateId }))}">${escapeHtml(w.templateName)}</a>.` : "",
    w.notes ? `“${escapeHtml(w.notes)}”` : "",
  ].filter(Boolean);
  return parts.length ? `<p class="workout-about">${parts.join(" ")}</p>` : "";
}

function setRow(s: ExerciseSet): string {
  const done = isDone(s);
  const planned = plannedText(s);
  const got = doneText(s);
  const missing = done && s.reps !== null && s.actualReps !== null ? s.reps - s.actualReps : 0;
  const short = missing > 0 ? `${missing} rep${missing === 1 ? "" : "s"} short` : "";
  return `<tr${done ? "" : ` class="workout-skipped"`}>
    <td class="ui-note">${s.setNumber}</td>
    <td class="ui-note">${escapeHtml(planned || "–")}</td>
    <td>${done ? escapeHtml(got) : "Not done"}${short ? ` <span class="ui-note">${escapeHtml(short)}</span>` : ""}${s.notes ? ` <span class="ui-note">${escapeHtml(s.notes)}</span>` : ""}</td>
    <td class="ui-number ui-note">${escapeHtml(restText(s.actualRestSeconds ?? s.restSeconds))}</td>
  </tr>`;
}

function exercise(e: WorkoutExercise, i: number): string {
  const volume = volumeOf(e.sets);
  return `<section class="workout-exercise">
    <h2><a href="${escapeHtml(formatAddress({ view: "exercises", item: e.exerciseId }))}">${i + 1}. ${escapeHtml(e.exerciseName)}</a>${volume > 0 ? `<span class="ui-note">${escapeHtml(kgText(volume))}</span>` : ""}</h2>
    ${e.notes ? `<p class="ui-note">${escapeHtml(e.notes)}</p>` : ""}
    ${
      e.sets.length
        ? `<table class="ui-table"><thead><tr><th scope="col">Set</th><th scope="col">Planned</th><th scope="col">Done</th><th scope="col" class="ui-number">Rest</th></tr></thead><tbody>${e.sets.map(setRow).join("")}</tbody></table>`
        : `<p class="ui-note">No sets</p>`
    }
  </section>`;
}

/** One workout: how long, how much, and each exercise planned against done. */
export function mountWorkout(root: HTMLElement, id: string): () => void {
  return mountItemPage<WorkoutDetail>(root, id, {
    view: "workouts",
    list: "Workouts",
    noun: "workout",
    load: async (workout) => {
      const res = await api.getWorkout(workout);
      if (!res.success) {
        if (res.error?.endsWith("not found")) return null;
        throw new Error(res.error ?? "no answer");
      }
      return res.data ?? null;
    },
    title: (w) => `${w.name || "Workout"}, ${new Date(w.date).toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short", year: new Date(w.date).getFullYear() === new Date().getFullYear() ? undefined : "numeric" })}`,
    details: (w) => `${figures(w)}${about(w)}${w.exercises.length ? `<div class="workout-exercises">${w.exercises.map(exercise).join("")}</div>` : emptyList("No exercises", "Nothing was added to this workout on the phone.")}`,
    form: null,
  });
}
