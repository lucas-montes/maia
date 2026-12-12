import { api, type Receipt, type ReceiptProgress } from "../../lib/api";
import { aiApi, routeWords } from "../../lib/aiSetup";
import { restingWords, taskHealth, type TaskHealth } from "../../lib/modelChoice";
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
 *  null when none is set up: the pipeline Read receipts again is empty or
 *  reading again is off (Settings › Models & pipelines). Same rule as the
 *  receipt's page. */
export async function betterModelLabel(): Promise<string | null> {
  try {
    const [p, reading] = await Promise.all([aiApi.pipelines(), aiApi.reading()]);
    const routes = p.pipelines.receiptOcrBetter ?? [];
    if (reading.escalate === "off" || !routes.length) return null;
    return routes.length === 1 ? `Read with ${routeWords(routes[0])}` : "Read with a better model";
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

/** The health of the local and the better models, for the buttons that read
 *  with them; null without the server. Asked again at most every 20 s. */
let healthAt = 0;
let health: { local: TaskHealth; better: TaskHealth } | null = null;
export async function readingHealth(again = false): Promise<{ local: TaskHealth; better: TaskHealth } | null> {
  if (!again && health && Date.now() - healthAt < 20_000) return health;
  try {
    const res = await api.modelHealth();
    if (!res.success || !res.data) return health;
    health = { local: taskHealth(res.data.models, "receiptOcr"), better: taskHealth(res.data.models, "receiptOcrBetter") };
    healthAt = Date.now();
  } catch {
    // Keep what was known.
  }
  return health;
}

/** Sends receipts to every local model, each asked in turn and every answer
 *  kept, after one question unless `ask` is false (one receipt, from its page).
 *  Receipts being read or confirmed are refused by the server and counted. */
export async function readAllLocal(receipts: Receipt[], ask = true): Promise<boolean> {
  const h = await readingHealth(true);
  const ids = h?.local.ids ?? [];
  const words = [
    ids.length ? `Each of ${ids.join(", ")} reads ${receipts.length === 1 ? "it" : "them"}, one model after the other (every receipt with the first, then with the next, so each loads once), and every answer is kept to compare.` : "Each local model reads it, and every answer is kept to compare.",
    "The most complete becomes the final, unless you fixed it by hand.",
    h?.local.resting.length ? `Resting now: ${restingWords(h.local)}.` : "",
  ];
  const title = receipts.length === 1 ? "Read it with every local model?" : `Read ${receipts.length} receipts with every local model?`;
  if (ask && !(await confirmDialog(title, words.filter(Boolean).join(" "), "Read"))) return false;
  // One request for all of them: the server reads them model by model.
  let sent = 0;
  let failed: string[] = [];
  try {
    const res = await api.readManyWithEachModel(receipts.map((r) => r.id));
    if (!res.success || !res.data) failed = receipts.map(() => res.error ?? "no answer");
    else {
      sent = res.data.accepted.length;
      failed = res.data.refused.map((x) => x.error);
    }
  } catch (e) {
    failed = receipts.map(() => (e instanceof Error ? e.message : String(e)));
  }
  if (failed.length) toast(`${sent} sent to the local models; ${failed.length} not: ${[...new Set(failed)].join("; ")}`, "err");
  else toast(`${sent} ${sent === 1 ? "receipt" : "receipts"} sent to the local models`, "ok");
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

/** Reads one receipt with the one model the user chose, local or better. The
 *  answer is kept with the others and becomes the final under the usual rule:
 *  on a first reading, or when it misses less, never over your fixes. */
export async function readWithModel(r: Receipt, model: string): Promise<boolean> {
  try {
    const res = await api.readManyWithEachModel([r.id], [model]);
    if (!res.success || !res.data) return say(`Not sent to ${model}`, res.error);
    if (res.data.refused.length) return say(`Not sent to ${model}`, res.data.refused[0].error);
    toast(`Sent to ${model}`, "ok");
    return true;
  } catch (e) {
    return say(`Not sent to ${model}`, e);
  }
}
