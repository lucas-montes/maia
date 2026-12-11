import type { Goal } from "./api";
import type { State } from "../ui/parts";

/* Goals as the phone shows them (`Goal.progressFrom` in
   mobile/lib/src/models/goal.dart). The desktop only reads them. */

type Target = Pick<Goal, "targetType" | "targetValue" | "baselineValue">;

/** 0..1 of the way from the baseline (or zero) to the target, or null when the
 *  goal has no measurable target or nothing recorded yet. */
export function progressOf(goal: Target, latest: number | null): number | null {
  if (goal.targetType === "none" || latest === null) return null;
  if (goal.targetType === "boolean") return latest >= 1 ? 1 : 0;
  if (goal.targetType !== "numeric" || goal.targetValue === null) return null;
  const baseline = goal.baselineValue ?? 0;
  const span = goal.targetValue - baseline;
  if (span === 0) return null;
  return Math.min(1, Math.max(0, (latest - baseline) / span));
}

const STATUS: Record<string, [order: number, words: string, state: State]> = {
  active: [0, "Active", "waiting"],
  planned: [1, "Planned", "busy"],
  done: [2, "Done", "done"],
  aborted: [3, "Aborted", "failed"],
};

export function statusWords(status: string): string {
  return STATUS[status]?.[1] ?? status;
}

export function statusState(status: string): State {
  return STATUS[status]?.[2] ?? "busy";
}

/** Active first, then planned, then done and aborted; the phone's order. */
export function statusOrder(status: string): number {
  return STATUS[status]?.[0] ?? 4;
}

export function amountText(value: number, unit: string | null): string {
  const n = value.toLocaleString(undefined, { maximumFractionDigits: 2 });
  return unit ? `${n} ${unit}` : n;
}

/** What the goal aims at: "100 kg", "Done or not", or "" for none. */
export function targetText(goal: Target & Pick<Goal, "unit">): string {
  if (goal.targetType === "boolean") return "Done or not";
  if (goal.targetType === "numeric" && goal.targetValue !== null) {
    const from = goal.baselineValue !== null ? `from ${amountText(goal.baselineValue, goal.unit)} to ` : "";
    return `${from}${amountText(goal.targetValue, goal.unit)}`;
  }
  return "";
}

/** The latest value as it reads: "80 of 100 kg", "Done", "Not yet". */
export function latestText(goal: Target & Pick<Goal, "unit">, latest: number | null): string {
  if (latest === null) return "";
  if (goal.targetType === "boolean") return latest >= 1 ? "Achieved" : "Not yet";
  if (goal.targetType === "numeric" && goal.targetValue !== null) {
    return `${latest.toLocaleString(undefined, { maximumFractionDigits: 2 })} of ${amountText(goal.targetValue, goal.unit)}`;
  }
  return amountText(latest, goal.unit);
}
