import { api, type Receipt, type ReceiptProgress } from "../../lib/api";
import { aiApi, LOGICS, logicLabel, routeModels, strategyChoices, strategyMenu, type StrategyChoice } from "../../lib/aiSetup";
import { idsHealth, restingWords } from "../../lib/modelChoice";
import { openMenu } from "../../ui/menu";
import { checklistDialog, confirmDialog, toast } from "../../lib/overlay";
import { beforeConfirming, deletionChoices } from "../../lib/receiptPage";
import { paidInCash } from "../../lib/receiptReading";
import { receiptRows, type ReceiptRow } from "../../lib/receiptProgress";
import { receiptsAtom } from "../../lib/stores";

/* Every receipt, and what can be done to one, for the list and the page alike. */

/** What only the server knows; null when it does not answer. */
let progress: ReceiptProgress | null = null;
let progressAt = 0;

/** When the server last said how long it had been reading. */
export const readingSince = (row: ReceiptRow): number | null => (row.elapsedMs === null ? null : progressAt - row.elapsedMs);

export async function loadReceipts(): Promise<ReceiptRow[]> {
  // The rows are local: without the server they are still worth showing.
  const [res, said] = await Promise.all([api.listReceipts(), api.receiptProgress().catch(() => null)]);
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  progress = said?.success ? (said.data ?? null) : null;
  progressAt = Date.now();
  receiptsAtom.set({ ...receiptsAtom.get(), items: res.data });
  return receiptRows(res.data, progress);
}

export const needsUser = (row: ReceiptRow): boolean => row.stage === "failed" || row.stage === "review";

/** The receipts that need the user, in the list's order. */
export function waitingIds(): string[] {
  return receiptRows(receiptsAtom.get().items, progress).filter(needsUser).map((row) => row.receipt.id);
}

function say(failed: string, error: unknown): false {
  toast(`${failed}: ${error instanceof Error ? error.message : (error ?? "no answer")}`, "err");
  return false;
}

/** Locks a checked receipt, asking first when something is still open. */
export async function confirmReceipt(id: string): Promise<boolean> {
  const failed = "Not confirmed";
  try {
    const page = await api.getReceiptMatching(id);
    if (!page.success || !page.data) return say(failed, page.error);
    const open = beforeConfirming(page.data, paidInCash(receiptsAtom.get().items.find((r) => r.id === id)?.parsedJson));
    if (open.length) {
      const later = page.data.transactionId || open.every((o) => o !== "no transaction") ? "" : " A later statement can still add its payment.";
      if (!(await confirmDialog("Confirm anyway?", `Still open: ${open.join(", ")}. Confirming locks the receipt as it is.${later}`, "Confirm", "btn-primary"))) return false;
    }
    const res = await api.confirmReceipt(id);
    return res.success || say(failed, res.error);
  } catch (e) {
    return say(failed, e);
  }
}

export async function reopenReceipt(id: string): Promise<boolean> {
  try {
    const res = await api.reopenReceipt(id);
    return res.success || say("Not reopened", res.error);
  } catch (e) {
    return say("Not reopened", e);
  }
}

/** Sends the picture to the strategy that reads new receipts again. A new
 *  reading becomes the current one only when it misses less, never over your
 *  corrections. The reading arrives later. */
export async function readAgain(r: Receipt): Promise<boolean> {
  try {
    const res = await api.reparseReceipt(r.id);
    return res.success || say("Not read again", res.error);
  } catch (e) {
    return say("Not read again", e);
  }
}

/** A receipt the model can read again: its picture is stored, it is not being
 *  read, and it is not confirmed (the server refuses those). */
export const canReadAgain = (row: ReceiptRow): boolean =>
  !row.receipt.confirmedAt && row.receipt.uploadStatus !== 4 && !!(row.receipt.remotePath || row.receipt.archivedPath);

/** The strategies that read receipts, each with which of its models rest now;
 *  [] without the server. */
export async function receiptStrategies(): Promise<StrategyChoice[]> {
  try {
    const [s, h] = await Promise.all([aiApi.strategies(), api.modelHealth().catch(() => null)]);
    const health = h?.success && h.data ? h.data.models : [];
    return strategyChoices(s, "receipt").map((c) => {
      const steps = s.strategies.find((x) => x.id === c.id)?.steps ?? [];
      const resting = restingWords(idsHealth(health, steps.flatMap(routeModels)));
      return resting ? { ...c, resting } : c;
    });
  } catch {
    return [];
  }
}

/** Opens Read ▾ under `anchor`: the strategy chosen, or null. */
export async function pickStrategy(anchor: HTMLElement): Promise<StrategyChoice | null> {
  const choices = await receiptStrategies();
  if (!choices.length) {
    toast("No strategy reads receipts: add one in Settings › Models & pipelines", "err");
    return null;
  }
  const id = await openMenu(anchor, strategyMenu(choices, "reads new receipts"), "Read with");
  return choices.find((c) => c.id === id) ?? null;
}

/** Reads receipts with a strategy, after one question when there are many.
 *  Every answer is kept to compare; a new reading becomes the current one only
 *  when it misses less, never over your corrections. Receipts being read or
 *  confirmed are refused by the server and counted. */
export async function readWithStrategy(receipts: Receipt[], strategy: StrategyChoice): Promise<boolean> {
  if (receipts.length > 1) {
    const words = [
      `${logicLabel(strategy.logic)}: ${LOGICS.find(([l]) => l === strategy.logic)?.[2] ?? ""}`,
      "The server reads them step by step, so each local model loads once. A new reading becomes the current one only when it misses less, never over your corrections.",
    ];
    if (!(await confirmDialog(`Read ${receipts.length} receipts with ${strategy.name}?`, words.join(" "), "Read"))) return false;
  }
  let sent = 0;
  let failed: string[] = [];
  try {
    const res = await api.readReceipts(
      receipts.map((r) => r.id),
      strategy.id,
    );
    if (!res.success || !res.data) failed = receipts.map(() => res.error ?? "no answer");
    else {
      sent = res.data.accepted.length;
      failed = res.data.refused.map((x) => x.error);
    }
  } catch (e) {
    failed = receipts.map(() => (e instanceof Error ? e.message : String(e)));
  }
  const what = sent === 1 ? "receipt" : "receipts";
  if (failed.length) toast(`${sent} sent to ${strategy.name}; ${failed.length} not: ${[...new Set(failed)].join("; ")}`, "err");
  else toast(receipts.length === 1 ? `Sent to ${strategy.name}` : `${sent} ${what} sent to ${strategy.name}`, "ok");
  return sent > 0;
}

/** Deletes a receipt, after asking which of its changes go with it. */
export async function deleteReceipt(id: string): Promise<boolean> {
  const failed = "Not deleted";
  try {
    const page = await api.getReceiptMatching(id);
    if (!page.success || !page.data) return say(failed, page.error);
    const choices = deletionChoices(page.data.effects);
    const words = ["The receipt and its picture are deleted for good.", page.data.transactionId ? "Its transaction stays, without a receipt." : "", choices.length ? "Tick what else to undo:" : ""];
    const undo = await checklistDialog("Delete this receipt?", words.filter(Boolean).join(" "), choices);
    if (!undo) return false;
    const res = await api.deleteReceipt(id, undo);
    if (!res.success) return say(failed, res.error);
    if (res.data?.pictureRemoved === false) toast("Receipt deleted, but its picture could not be removed", "err");
    return true;
  } catch (e) {
    return say(failed, e);
  }
}
