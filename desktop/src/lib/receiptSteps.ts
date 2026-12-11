import type { Step, StepState } from "../ui/review";
import type { MatchingPage, Receipt, ReceiptEffect } from "./api";
import { failedChecks } from "./receiptPage";
import type { ReceiptRow, StepState as RowState } from "./receiptProgress";
import { isOldReading, paidInCash, readReading } from "./receiptReading";

/* What is decided on a receipt and what is left, for the strip on its page. */

/** Who decided something, in a word or two. A line's rule is a name the shop was
 *  taught before. */
export function decidedBy(source: string | null, remembered = false): string {
  if (source === "manual") return "You";
  if (source === "ai") return "AI";
  if (source === "auto") return remembered ? "Remembered" : "Rule";
  return "";
}

const count = (n: number, one: string): string => `${n} ${one}${n === 1 ? "" : "s"}`;

function readStep(r: Receipt, page: MatchingPage | null): Step {
  const title = "Read";
  if (r.uploadStatus === 4) return { state: "busy", title, detail: r.parsed ? "Being read again" : "Waiting for the model" };
  if (!r.parsed) {
    const failed = r.uploadStatus === 3 || !!r.parseError;
    return failed ? { state: "failed", title: "Not read", detail: r.parseError ?? "The upload failed" } : { state: "left", title: "Not read yet", detail: "Read it to go on" };
  }
  const failed = failedChecks(page?.checks);
  if (failed.length) return { state: "left", title, detail: `Check ${failed[0]}${failed.length > 1 ? `, +${failed.length - 1} more` : ""}` };
  const reading = readReading(r.parsedJson);
  const by = r.corrected ? "Corrected by you" : page?.readBy ? `By ${page.readBy}` : "";
  const old = reading && isOldReading(reading) ? "By an old reader: read it again for more" : "";
  return { state: "done", title, detail: old || by || "Everything adds up" };
}

function matchStep(page: MatchingPage, cash: boolean): Step {
  const left = [
    ...(page.store ? [] : ["shop"]),
    ...(page.transactionId || cash ? [] : ["payment"]),
    ...(page.recommendations.some((r) => r.kind === "rename") ? ["the shop's name"] : []),
  ];
  const title = "Shop and payment";
  if (left.length) return { state: "left", title, detail: `${left.length} left: ${left.join(", ")}` };
  const [shop, paid] = [decidedBy(page.storeSource), decidedBy(page.linkSource)];
  if (!page.transactionId) return { state: "done", title, detail: `Shop: ${shop}. Paid in cash` };
  return { state: "done", title, detail: shop === paid ? `Both: ${shop}` : `Shop: ${shop}. Payment: ${paid}` };
}

function linesStep(page: MatchingPage): Step {
  const products = page.lines.filter((l) => l.kind === "product");
  const open = products.filter((l) => !l.matched);
  if (!products.length) return { state: "done", title: "Lines", detail: "Nothing to match" };
  if (!open.length) return { state: "done", title: count(products.length, "line"), detail: "All have an ingredient" };
  const names = open.slice(0, 2).map((l) => l.name).join(", ");
  return { state: "left", title: `${products.length - open.length} of ${count(products.length, "line")}`, detail: `${open.length} left: ${names}${open.length > 2 ? "…" : ""}` };
}

/** The four steps. A confirmed receipt has nothing left, whatever was open when
 *  the user confirmed it. */
export function receiptSteps(r: Receipt, page: MatchingPage | null): Step[] {
  const read = readStep(r, page);
  const later = (title: string): Step => ({ state: "todo", title, detail: "After it is read" });
  const steps: Step[] = page?.read && r.parsed ? [read, matchStep(page, paidInCash(r.parsedJson)), linesStep(page)] : [read, later("Shop and payment"), later("Lines")];
  if (!r.confirmedAt) return [...steps, { state: "todo", title: "Confirm", detail: "Files the picture and locks the receipt" }];
  const settled = steps.map((s): Step => (s.state === "left" ? { ...s, state: "todo", detail: s.detail.replace(" left: ", " left open: ") } : s));
  return [...settled, { state: "done", title: "Confirmed", detail: new Date(r.confirmedAt).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" }) }];
}

const ROW_STATES: Record<RowState, StepState> = { done: "done", now: "busy", you: "left", bad: "failed", todo: "todo" };

export function rowSteps(row: ReceiptRow): StepState[] {
  return row.steps.map((s) => ROW_STATES[s]);
}

/** The changes a receipt made that still stand, for the History button. */
export function changesMade(effects: ReceiptEffect[]): number {
  return effects.filter((e) => e.undoneAt === null).length;
}
