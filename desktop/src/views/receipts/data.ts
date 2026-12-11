import { api, type Receipt, type ReceiptProgress } from "../../lib/api";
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

/** Sends the picture to the model again, asking first when that would replace what
 *  the user corrected. The new reading arrives later. */
export async function readAgain(r: Receipt): Promise<boolean> {
  if (r.corrected && !(await confirmDialog("Read again?", "A new reading replaces your corrections.", "Read again"))) return false;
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

/** Sends many pictures to the model again, after one question. The server reads
 *  a few at a time; the list shows each one's turn. */
export async function readAllAgain(receipts: Receipt[]): Promise<boolean> {
  if (receipts.length === 1) return readAgain(receipts[0]);
  const corrected = receipts.filter((r) => r.corrected).length;
  const read = receipts.filter((r) => r.parsed).length;
  const words = [
    "Each picture goes to the model again; the server reads a few at a time.",
    corrected ? `${corrected} ${corrected === 1 ? "has" : "have"} your corrections, which the new reading replaces.` : "",
    read ? `${read === receipts.length ? "Those" : `The ${read}`} already read keep their reading if the new one fails.` : "",
  ];
  if (!(await confirmDialog(`Read ${receipts.length} receipts again?`, words.filter(Boolean).join(" "), "Read again"))) return false;
  const failed: string[] = [];
  for (const r of receipts) {
    try {
      const res = await api.reparseReceipt(r.id);
      if (!res.success) failed.push(res.error ?? "no answer");
    } catch (e) {
      failed.push(e instanceof Error ? e.message : String(e));
    }
  }
  const sent = receipts.length - failed.length;
  if (failed.length) toast(`${sent} sent to be read again; ${failed.length} not: ${[...new Set(failed)].join("; ")}`, "err");
  else toast(`${sent} receipts sent to be read again`, "ok");
  return sent > 0;
}

/** The label of the button that reads ticked receipts with a better model, or
 *  null when none is set up: `tasks.receiptOcrBetter` is empty or escalation is
 *  off. Same rule as the receipt's page. */
export async function betterModelLabel(): Promise<string | null> {
  try {
    const res = await api.readSettings();
    const s = res.success ? res.data?.effective : null;
    const models = s?.tasks?.receiptOcrBetter ?? [];
    if (!s || s.receiptOcr?.escalate === "off" || !models.length) return null;
    return models.length === 1 ? `Read with ${models[0]}` : "Read with a better model";
  } catch {
    return null;
  }
}

/** Sends many read receipts to the better models, after one question. Each new
 *  reading is kept beside the current one and replaces it only when it misses
 *  less and was not corrected. Receipts never read are skipped: read them first. */
export async function readAllBetter(receipts: Receipt[]): Promise<boolean> {
  const read = receipts.filter((r) => r.parsed);
  const skipped = receipts.length - read.length;
  if (!read.length) {
    toast("None of the ticked receipts has been read yet: read them first", "err");
    return false;
  }
  const words = [
    `Each picture goes to the better model; the server reads a few at a time.`,
    "A new reading replaces the current one only when it misses less and you have not corrected it; otherwise pick from it in Compare readings.",
    skipped ? `${skipped} not read yet ${skipped === 1 ? "is" : "are"} left out.` : "",
  ];
  const title = read.length === 1 ? "Read it with a better model?" : `Read ${read.length} receipts with a better model?`;
  if (!(await confirmDialog(title, words.filter(Boolean).join(" "), "Read"))) return false;
  const failed: string[] = [];
  for (const r of read) {
    try {
      const res = await api.readWithBetterModel(r.id);
      if (!res.success) failed.push(res.error ?? "no answer");
    } catch (e) {
      failed.push(e instanceof Error ? e.message : String(e));
    }
  }
  const sent = read.length - failed.length;
  if (failed.length) toast(`${sent} sent to a better model; ${failed.length} not: ${[...new Set(failed)].join("; ")}`, "err");
  else toast(`${sent} ${sent === 1 ? "receipt" : "receipts"} sent to a better model`, "ok");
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
