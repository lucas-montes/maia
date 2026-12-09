import { formatAddress } from "../lib/address";
import { api, type ExerciseDetail, type TrainedWorkout } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { bestEver, bestSet, changeText, setValue, measureOf, progress, questions, setText, shortSetText, sixMonthsBefore, textList, valueText, volumeKg, type Measure } from "../lib/exerciseHistory";
import { datedLine } from "../ui/chart";
import { mountItemPage } from "../ui/itemPage";
import { button, emptyList, errorText, facts } from "../ui/parts";
import { sortButton, wireTableSorts } from "../ui/sort";

const BEST: Record<Measure, string> = { weight: "Heaviest set", distance: "Longest distance", time: "Longest time", reps: "Most repetitions" };

const day = (ms: number, year = false): string => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "long", ...(year ? { year: "numeric" } : {}) });

/** The last six months, until now; less when the first workout ever is later. */
function period(workouts: TrainedWorkout[]): [from: number, to: number] {
  const now = new Date();
  const first = workouts.length ? workouts[workouts.length - 1].date : 0;
  return [Math.max(sixMonthsBefore(now), Math.min(first, now.getTime())), now.getTime()];
}

// ---- How to do it ----

function howTo(e: ExerciseDetail): string {
  const steps = textList(e.instructions);
  const tips = textList(e.tips);
  const asked = questions(e.faqs, e.name);
  const about: [string, string | null][] = [["Body part", e.bodyPart], ["Equipment", e.equipment], ["Works", e.primaryMuscle], ["Also works", e.secondaryMuscle]];
  // One made on the phone can have nothing but a name.
  if (!e.hasImage && !e.hasVideo && !steps.length && !tips.length && !asked.length && about.every(([, value]) => !value)) return "";
  const items = (list: string[]): string => list.map((s) => `<li>${escapeHtml(s)}</li>`).join("");
  return `
    <section class="exercise-how" aria-label="How to do it">
      ${e.hasImage || e.hasVideo ? `<div class="exercise-media" data-slot="media"></div>` : ""}
      ${about.some(([, value]) => value) ? facts(about) : ""}
      ${steps.length ? `<div><h2>How to do it</h2><ol>${items(steps)}</ol></div>` : ""}
      ${tips.length ? `<details><summary>Tips</summary><ul>${items(tips)}</ul></details>` : ""}
      ${
        asked.length
          ? `<details><summary>Common questions</summary>${asked.map((q) => `${q.question ? `<h3>${escapeHtml(q.question)}</h3>` : ""}${q.answer.map((a) => `<p>${escapeHtml(a)}</p>`).join("")}`).join("")}</details>`
          : ""
      }
    </section>`;
}

/** The picture, and a button that opens the video in the system's player: the
 *  window does not play video, as WebKitGTK froze the page on these. */
async function showMedia(slot: HTMLElement, e: ExerciseDetail, gone: () => boolean): Promise<void> {
  let picture: string | null = null;
  if (e.hasImage) {
    try {
      picture = (await api.exercisePicture(e.id)).data ?? null;
    } catch {
      picture = null;
    }
  }
  if (gone()) return;
  if (!picture && !e.hasVideo) return slot.remove();
  slot.innerHTML = `${picture ? `<img alt="${escapeHtml(e.name)}">` : ""}${e.hasVideo ? `<div class="exercise-video">${button({ label: "Play video", action: "video" })}<span class="ui-note" data-slot="video-note"></span></div>` : ""}`;
  const img = slot.querySelector("img");
  if (img && picture) img.src = picture;
  slot.querySelector<HTMLElement>("[data-action='video']")?.addEventListener("click", async () => {
    const note = slot.querySelector<HTMLElement>("[data-slot='video-note']")!;
    note.textContent = "";
    try {
      const res = await api.openExerciseVideo(e.id);
      if (!res.success) note.textContent = res.error ?? "Could not open the video";
    } catch (error) {
      note.textContent = errorText(error);
    }
  });
}

// ---- Progress ----

function workoutRow(w: TrainedWorkout, measure: Measure): string {
  const top = bestSet(w.sets, measure);
  const sets = w.sets.map((s) => `<span${s === top ? ` class="is-top"` : ""}>${escapeHtml(shortSetText(s, measure))}</span>`).join("");
  const year = new Date(w.date).getFullYear() !== new Date().getFullYear();
  return `<tr>
    <td data-v="${w.date}">${escapeHtml(new Date(w.date).toLocaleDateString(undefined, { day: "numeric", month: "short", ...(year ? { year: "numeric" } : {}) }))}</td>
    <td class="ui-hide-narrow"><a class="ui-note" href="${escapeHtml(formatAddress({ view: "workouts", item: w.id }))}">${escapeHtml(w.name || "Workout")}</a></td>
    <td data-v="${top ? (setValue(top, measure) ?? "") : ""}"><div class="exercise-sets">${sets}</div></td>
    ${measure === "weight" ? `<td class="ui-number" data-v="${volumeKg(w.sets)}">${Math.round(volumeKg(w.sets)).toLocaleString()} kg</td>` : ""}
  </tr>`;
}

function trained(e: ExerciseDetail): string {
  if (!e.workouts.length) {
    return `<section class="exercise-progress" aria-label="Progress">${emptyList("Not trained yet", "Your sets show up here once a workout on the phone has this exercise.")}</section>`;
  }
  const measure = measureOf(e.workouts);
  const best = bestEver(e.workouts, measure);
  const [from, to] = period(e.workouts);
  const points = progress(e.workouts, measure, from, to);
  const count = e.workouts.filter((w) => w.date >= from && w.date <= to).length;
  const bestYear = best !== null && new Date(best.date).getFullYear() !== new Date().getFullYear();
  return `
    <section class="exercise-progress" aria-label="Progress">
      <div class="exercise-figures">
        ${best ? `<div><h2>${BEST[measure]}</h2><p><strong>${escapeHtml(setText(best.set))}</strong> <span class="ui-note">on ${escapeHtml(day(best.date, bestYear))}</span></p></div>` : ""}
        ${points.length > 1 ? `<div><small>Since ${escapeHtml(day(points[0].date))}</small><b>${escapeHtml(changeText(points, measure))}</b></div>` : ""}
        <div><small>Workouts in 6 months</small><b>${count.toLocaleString()}</b></div>
      </div>
      ${
        points.length > 1
          ? `<div><small>Best set of each workout, last 6 months</small><div class="ui-chart exercise-chart"><canvas role="img" aria-label="Best set of each workout over the last 6 months, from ${escapeHtml(valueText(points[0].value, measure))} to ${escapeHtml(valueText(points[points.length - 1].value, measure))}"></canvas></div></div>`
          : ""
      }
      <div>
        <h2>Workouts</h2>
        <table class="ui-table" data-sorts="exercise-workouts">
          <thead><tr><th scope="col">${sortButton("0", "Date")}</th><th scope="col" class="ui-hide-narrow">${sortButton("1", "Workout")}</th><th scope="col">${sortButton("2", measure === "weight" ? "Sets, kg × reps" : "Sets")}</th>${measure === "weight" ? `<th scope="col" class="ui-number">${sortButton("3", "Volume")}</th>` : ""}</tr></thead>
          <tbody>${e.workouts.map((w) => workoutRow(w, measure)).join("")}</tbody>
        </table>
      </div>
    </section>`;
}

/** One exercise: how to do it, and how it has gone. */
export function mountExercise(root: HTMLElement, id: string): () => void {
  return mountItemPage<ExerciseDetail>(root, id, {
    view: "exercises",
    list: "Exercises",
    noun: "exercise",
    load: async (exercise) => {
      const res = await api.getExercise(exercise);
      if (!res.success) throw new Error(res.error ?? "no answer");
      return res.data ?? null;
    },
    title: (e) => e.name,
    details: (e) => {
      const how = howTo(e);
      return `<div class="exercise${how ? "" : " is-bare"}">${how}${trained(e)}</div>`;
    },
    onDetails: (element, e) => {
      let gone = false;
      const media = element.querySelector<HTMLElement>("[data-slot='media']");
      if (media) void showMedia(media, e, () => gone);
      const canvas = element.querySelector("canvas");
      const measure = measureOf(e.workouts);
      const [from, to] = period(e.workouts);
      const chart =
        canvas &&
        datedLine(canvas, {
          points: progress(e.workouts, measure, from, to).map((p) => ({ date: p.date, value: p.value, words: setText(p.set) })),
          from,
          to,
          format: (v) => valueText(v, measure),
        });
      const unsort = wireTableSorts(element);
      return () => {
        unsort();
        gone = true;
        chart?.destroy();
      };
    },
    form: null,
  });
}
