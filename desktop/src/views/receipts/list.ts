import { goTo } from "../../lib/address";
import type { Receipt } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { ISSUES, readingFor, STEPS, type ReceiptRow } from "../../lib/receiptProgress";
import { readReading } from "../../lib/receiptReading";
import { rowSteps } from "../../lib/receiptSteps";
import { receiptsAtom } from "../../lib/stores";
import { notice, problem, type ButtonSpec } from "../../ui/parts";
import { mountQueuePage } from "../../ui/queuePage";
import { progressHead, progressHtml, reached } from "../../ui/review";
import { readButtonState } from "../../lib/modelChoice";
import { betterModelLabel, canReadAgain, confirmReceipt, loadReceipts, needsUser, readAgain, readAllAgain, readAllBetter, readAllLocal, readingHealth, readingSince } from "./data";
import { importFiles, importFolder } from "./importing";

/** How often the list looks for changes: often while a receipt is being read,
 *  otherwise only for what a phone may have sent. */
const BUSY_MS = 3000;
const QUIET_MS = 15_000;

/** A receipt's name: its shop, or when it was sent while nobody knows the shop. */
export function receiptName(r: Receipt): string {
  return readReading(r.parsedJson)?.merchant ?? `Sent ${new Date(r.createdAt).toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" })}`;
}

export function receiptDay(r: Receipt): string {
  const day = readReading(r.parsedJson)?.date?.slice(0, 10) ?? "";
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) return day;
  const date = new Date(`${day}T12:00:00`);
  return date.toLocaleDateString(undefined, { day: "numeric", month: "short", year: date.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
}

export function money(n: number, currency: string | null = ""): string {
  return `${n.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })}${currency ? ` ${currency}` : ""}`;
}

function statusCell(row: ReceiptRow): string {
  const since = readingSince(row);
  const color = row.stage === "failed" ? "failed" : row.stage === "review" ? (row.ready ? "done" : "waiting") : "busy";
  return `<span class="ui-state-${color}" title="${escapeHtml(row.detail)}"${since === null ? "" : ` data-since="${since}"`}>${escapeHtml(row.now)}</span>`;
}

function nextStep(row: ReceiptRow): ButtonSpec | null {
  if (row.action === "confirm") return { label: "Confirm", kind: "main", action: "confirm", hint: "Everything is matched: lock the receipt as it is and file its picture." };
  if (row.action === "read") return { label: row.stage === "failed" ? "Read again" : "Read", action: "read", hint: row.stage === "failed" ? "Reading failed. Try again, for a timeout or a model that was busy; the error is under Status." : "Send the picture to the model to read it." };
  return row.action === "check" ? { label: "Check", action: "check", hint: "Open the receipt to settle what the rules left open." } : null;
}

/** Every receipt and how far it got. Pictures are sent from here too. */
export function mountReceiptList(root: HTMLElement): () => void {
  const picker = Object.assign(document.createElement("input"), { type: "file", accept: "image/*", multiple: true, hidden: true });

  // The ticked bar reads this array each time it is drawn, so the better-model
  // button appears once the settings say one is set up.
  const bulkActions: ButtonSpec[] = [
    { label: "Read with local models", kind: "main", action: "read-local", hint: "Each local model reads every ticked receipt, one after the other, and every answer is kept to compare. The most complete becomes the final, unless you fixed it by hand." },
    { label: "Read again", action: "read", hint: "Read every ticked receipt again from scratch, after one question. Use after changing models or for a batch that was misread." },
  ];
  // The better models' button says before a click which of them can answer.
  void Promise.all([betterModelLabel(), readingHealth()]).then(([label, health]) => {
    if (!label) return;
    // Unknown health (the request failed) says nothing either way.
    const { usable, note } = health ? readButtonState(health.better) : { usable: true, note: "" };
    bulkActions.splice(1, 0, {
      label: usable ? label : `${label} (none ready)`,
      action: "read-better",
      disabled: !usable,
      hint: `Read every ticked receipt that was read already with a stronger model, after one question. Each new reading replaces the current one only if it misses less and you have not corrected it.${note ? ` Now: ${note}.` : ""}`,
    });
    list.redraw();
  });

  const list = mountQueuePage<ReceiptRow>(root, {
    view: "receipts",
    title: "Receipts",
    many: "receipts",
    id: (row) => row.receipt.id,
    text: (row) => {
      const reading = readReading(row.receipt.parsedJson);
      return [receiptName(row.receipt), reading?.brand, receiptDay(row.receipt), reading?.total, ...(reading?.items.map((i) => i.name) ?? [])].filter(Boolean).join(" ");
    },
    columns: [
      { title: "Receipt", cell: (row) => escapeHtml(receiptName(row.receipt)), sort: (row) => receiptName(row.receipt) },
      { title: "Date", cell: (row) => escapeHtml(receiptDay(row.receipt)), sort: (row) => readReading(row.receipt.parsedJson)?.date?.slice(0, 10), className: "rv-date ui-hide-narrow" },
      {
        title: "Total",
        className: "ui-number",
        sort: (row) => readReading(row.receipt.parsedJson)?.total,
        cell: (row) => {
          const reading = readReading(row.receipt.parsedJson);
          return reading?.total === null || !reading ? "" : escapeHtml(money(reading.total, reading.currency));
        },
      },
      { title: progressHead(STEPS), className: "rv-steps-cell", cell: (row) => progressHtml(STEPS, rowSteps(row)), sort: (row) => reached(rowSteps(row)) },
      { title: "Status", cell: statusCell },
    ],
    stages: [
      { key: "you", label: "Needs you", state: "waiting", match: needsUser },
      { key: "failed", label: "Not read", state: "failed", match: (row) => row.stage === "failed" },
      { key: "reading", label: "Being read", state: "busy", match: (row) => row.stage === "waiting" },
      { key: "open", label: "Still open", state: "waiting", match: (row) => row.stage === "confirmed" && row.leftOpen > 0 },
      { key: "confirmed", label: "Confirmed", state: "done", match: (row) => row.stage === "confirmed" },
    ],
    status: { names: STEPS, of: rowSteps, none: "Not uploaded" },
    issues: { label: "Issue", names: ISSUES, of: (row) => row.issues },
    next: nextStep,
    // Tick receipts (shift for a run of them, or every one shown) and read them again.
    bulk: {
      can: canReadAgain,
      actions: bulkActions,
      run: (action, rows) => (action === "read-better" ? readAllBetter : action === "read-local" ? readAllLocal : readAllAgain)(rows.map((row) => row.receipt)),
    },
    actions: [
      { label: "Import a folder", action: "folder", hint: "Send every picture in a folder, such as an old phone backup. Pictures already sent are skipped." },
      { label: "Import pictures", kind: "main", action: "pictures", hint: "Choose receipt pictures on this computer and send them to be read." },
    ],
    onAction: async (action, row, pressed) => {
      if (action === "pictures") {
        picker.value = "";
        picker.click();
      } else if (action === "folder") void importFolder();
      else if (row && action === "check") goTo("receipts", row.receipt.id);
      else if (row) {
        pressed.disabled = true;
        const done = await (action === "confirm" ? confirmReceipt(row.receipt.id) : readAgain(row.receipt));
        if (done) await list.reload();
        else pressed.disabled = false;
      }
    },
    load: loadReceipts,
    every: (rows) => (rows.some((row) => row.receipt.uploadStatus === 4) ? BUSY_MS : QUIET_MS),
    banner: () => {
      const { status, message } = receiptsAtom.get();
      if (!message) return "";
      return status === "error" ? problem(message) : notice(escapeHtml(message));
    },
    empty: { title: "No receipts yet", how: "Photograph one with the phone, or import pictures." },
  });
  list.element.append(picker);
  picker.addEventListener("change", () => void importFiles([...(picker.files ?? [])]));

  // An import says how it goes through the store; each thing it says is also a
  // reason to look at the rows. Loading them changes the store too, but says nothing.
  let said = receiptsAtom.get().message;
  const unsub = receiptsAtom.listen(({ message }) => {
    if (message === said) return;
    said = message;
    list.redraw();
    void list.reload();
  });
  const clock = window.setInterval(() => {
    list.element.querySelectorAll<HTMLElement>("[data-since]").forEach((cell) => {
      cell.textContent = readingFor(Date.now() - Number(cell.dataset.since));
    });
  }, 1000);
  return () => {
    window.clearInterval(clock);
    unsub();
    list.dispose();
  };
}
