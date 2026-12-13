import type { ModelStatus } from "./api";

/* Which models can answer now, from `GET /models/health`, said before the
   user clicks: a model out of quota or with a refused key is known already,
   so Read ▾ says so beside the strategy that uses it. */

export interface Resting {
  id: string;
  /** Why, in a few words: "quota used up", "key refused", "rate limited". */
  why: string;
  /** When it is asked again in turn; null when it waits for a new key. */
  until: number | null;
}

export interface TaskHealth {
  /** Every model asked about. */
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

/** The health of the given models, each once, in their order; a model the
 *  server does not report is left out. */
export function idsHealth(models: ModelStatus[], ids: string[]): TaskHealth {
  const mine = [...new Set(ids)].flatMap((id) => models.filter((m) => m.modelId === id));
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

