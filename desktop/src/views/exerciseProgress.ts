import { api, isEnvelopeFailure, unwrapList } from "../lib/api";
import { lineChart, type DrawnChart } from "../ui/chart";
import { errorText, problem } from "../ui/parts";

interface Progress {
  /** Draws the weights lifted in this exercise; null clears it. */
  show(exerciseId: string | null): void;
  dispose(): void;
}

/** The weights lifted over time in one exercise, for the Exercises page. */
export function mountExerciseProgress(root: HTMLElement): Progress {
  let chart: DrawnChart | null = null;
  let shown: string | null = null;

  const clear = (html: string): void => {
    chart?.destroy();
    chart = null;
    root.innerHTML = html;
  };

  const load = async (id: string): Promise<void> => {
    try {
      const res = await api.exerciseProgression(id);
      const failure = isEnvelopeFailure(res);
      if (failure) throw new Error(failure);
      if (shown !== id) return;
      const sets = unwrapList(res) as { date: number; weightKg: number; reps: number | null }[];
      if (!sets.length) return clear(`<div class="ui-card">No weights logged for this exercise.</div>`);
      clear(`<div class="ui-card"><div class="ui-chart"><canvas role="img" aria-label="Weight lifted over time"></canvas></div></div>`);
      const day = (i: number): string => new Date(sets[i].date).toLocaleDateString();
      chart = lineChart(root.querySelector("canvas")!, {
        labels: sets.map((_, i) => day(i)),
        series: [{ name: "Weight", values: sets.map((s) => s.weightKg) }],
        format: (v) => `${v} kg`,
        fromLowest: true,
        heading: (i) => (sets[i].reps === null ? day(i) : `${day(i)}, ${sets[i].reps} reps`),
      });
    } catch (e) {
      if (shown === id) clear(problem(`Could not load the progress: ${errorText(e)}`));
    }
  };

  return {
    show(id) {
      if (id === shown) return;
      shown = id;
      clear("");
      if (id) void load(id);
    },
    dispose: () => chart?.destroy(),
  };
}
