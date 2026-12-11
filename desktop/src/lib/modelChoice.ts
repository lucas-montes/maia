import type { ModelStatus } from "./api";

/* Which of a task's models can answer now, from `GET /models/health`, said
   before the user clicks: a better model out of quota or with a refused key is
   known already, so the button says so instead of failing. */

export interface Resting {
  id: string;
  /** Why, in a few words: "quota used up", "key refused", "rate limited". */
  why: string;
  /** When it is asked again in turn; null when it waits for a new key. */
  until: number | null;
}

export interface TaskHealth {
  /** Every model serving the task. */
  ids: string[];
  ready: string[];
  resting: Resting[];
}

/** `health.failure` (`ai::reply::Failure`) in words. */
const WHY: Record<string, string> = {
  quota_exhausted: "quota used up",
  rate_limited: "rate limited",
  api_error: "provider failing",
  network_error: "unreachable",
  timeout: "timing out",
};

/** The health of the models serving `task` (`receiptOcr`, `receiptOcrBetter`). */
export function taskHealth(models: ModelStatus[], task: string): TaskHealth {
  const mine = models.filter((m) => m.tasks.includes(task));
  const resting = mine
    .filter((m) => !m.available)
    .map((m): Resting => ({
      id: m.modelId,
      why: m.state === "disabled" ? "key refused" : (WHY[m.failure ?? ""] ?? m.failure?.replace(/_/g, " ") ?? (m.lastError ? "failing" : "resting")),
      until: m.state === "disabled" ? null : m.coolingUntil,
    }));
  return { ids: mine.map((m) => m.modelId), ready: mine.filter((m) => m.available).map((m) => m.modelId), resting };
}

/** "gemini-flash: quota used up until 15:10" for each resting model. */
export function restingWords(h: TaskHealth, now = Date.now()): string {
  return h.resting
    .map((r) => {
      if (r.until === null) return `${r.id}: ${r.why}`;
      const mins = Math.max(1, Math.round((r.until - now) / 60_000));
      const at = new Date(r.until).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
      return `${r.id}: ${r.why}, back ${mins < 60 ? `in ${mins} min` : `at ${at}`}`;
    })
    .join("; ");
}

/** What the button that reads with these models says before a click: whether
 *  it can do anything, and a short note when some or all of its models rest. */
export function readButtonState(h: TaskHealth | null, now = Date.now()): { usable: boolean; note: string } {
  if (!h || !h.ids.length) return { usable: false, note: "none set up" };
  if (!h.resting.length) return { usable: true, note: "" };
  if (!h.ready.length) return { usable: false, note: `none can answer now: ${restingWords(h, now)}` };
  return { usable: true, note: `${h.ready.length} of ${h.ids.length} ready; ${restingWords(h, now)}` };
}

/** One model the user can choose to read a picture with. */
export interface ModelPick {
  id: string;
  /** `local` serves `receiptOcr`; `better` serves `receiptOcrBetter`. */
  group: "local" | "better";
  ready: boolean;
  /** "ready", or why it rests: "quota used up, back in 25 min". */
  note: string;
}

/** Every model that reads pictures, local ones first, each once, with whether
 *  it can answer now. A resting model can still be chosen: it is asked anyway. */
export function readingModels(h: { local: TaskHealth; better: TaskHealth }, now = Date.now()): ModelPick[] {
  const seen = new Set<string>();
  const picks: ModelPick[] = [];
  for (const [group, t] of [["local", h.local], ["better", h.better]] as const) {
    for (const id of t.ids) {
      if (seen.has(id)) continue;
      seen.add(id);
      const rest = t.resting.find((r) => r.id === id);
      const note = rest ? restingWords({ ids: [id], ready: [], resting: [rest] }, now).slice(id.length + 2) : "ready";
      picks.push({ id, group, ready: !rest, note });
    }
  }
  return picks;
}
