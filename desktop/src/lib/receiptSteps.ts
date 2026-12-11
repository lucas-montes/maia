import type { StepState } from "../ui/review";
import type { ReceiptEffect } from "./api";
import type { ReceiptRow, StepState as RowState } from "./receiptProgress";

/* Who decided what on a receipt, and the list's progress dots. */

/** Who decided something, in a word or two. A line's rule is a name the shop was
 *  taught before. */
export function decidedBy(source: string | null, remembered = false): string {
  if (source === "manual") return "You";
  if (source === "ai") return "AI";
  if (source === "auto") return remembered ? "Remembered" : "Rule";
  return "";
}

const ROW_STATES: Record<RowState, StepState> = { done: "done", now: "busy", you: "left", bad: "failed", todo: "todo" };

export function rowSteps(row: ReceiptRow): StepState[] {
  return row.steps.map((s) => ROW_STATES[s]);
}

/** The changes a receipt made that still stand, for the History button. */
export function changesMade(effects: ReceiptEffect[]): number {
  return effects.filter((e) => e.undoneAt === null).length;
}
