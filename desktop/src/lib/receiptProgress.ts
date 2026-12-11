import type { Receipt, ReceiptCheck, ReceiptProgress } from "./api";
import { failedChecks } from "./receiptPage";
import { paidInCash, readReading } from "./receiptReading";

/** Where a receipt is on its way from picture to confirmed. */
export type Stage = "failed" | "waiting" | "review" | "confirmed";

/** done; now: the server is on it; you: needs the user; bad: failed; todo. */
export type StepState = "done" | "now" | "you" | "bad" | "todo";

export const STEPS = ["Uploaded", "Read", "Matched", "Confirmed"] as const;

export interface ReceiptRow {
  receipt: Receipt;
  stage: Stage;
  /** One per entry of `STEPS`. */
  steps: StepState[];
  /** What is happening or missing, in a few words. */
  now: string;
  /** The whole story, when `now` leaves something out. */
  detail: string;
  /** For one being read: how long the server had been at it when it answered. */
  elapsedMs: number | null;
  action: "read" | "check" | "confirm" | null;
  /** Nothing is left to look at: only the confirmation. */
  ready: boolean;
  /** Confirmed, but still without a transaction or with products to identify. */
  leftOpen: number;
  /** What is wrong or open, as keys of `ISSUES`, for the Issue filter. */
  issues: string[];
}

/** Every issue a row can have, for the Issue filter: failed checks first. */
export const ISSUES: [key: string, words: string][] = [
  ["lines_total", "Total is off"],
  ["line_prices", "Line prices are off"],
  ["vat", "VAT is off"],
  ["date", "Date looks wrong"],
  ["tax_id", "Tax number is wrong"],
  ["check", "Another check failed"],
  ["store", "Unknown store"],
  ["transaction", "No transaction"],
  ["lines", "Lines unmatched"],
  ["products", "Products to identify"],
  ["unread", "Could not be read"],
];

const CHECK_SHORT: Record<string, string> = {
  lines_total: "Total is off",
  line_prices: "Line prices are off",
  vat: "VAT is off",
  date: "Date looks wrong",
  tax_id: "Tax number is wrong",
};

function checkShort(c: ReceiptCheck): string {
  return CHECK_SHORT[c.name] ?? "A check failed";
}

export function ordinal(n: number): string {
  const tens = n % 100;
  const suffix = tens >= 11 && tens <= 13 ? "th" : (["th", "st", "nd", "rd"][n % 10] ?? "th");
  return `${n}${suffix}`;
}

export function readingFor(ms: number): string {
  return `Being read, ${Math.max(0, Math.floor(ms / 1000))} s`;
}

/** One receipt's row. `progress` is null when the server did not answer: the
 *  row then says only what the database knows, and never "ready". */
export function receiptRow(r: Receipt, progress: ReceiptProgress | null): ReceiptRow {
  const row = (stage: Stage, steps: StepState[], now: string, more: Partial<ReceiptRow> = {}): ReceiptRow => ({
    receipt: r,
    stage,
    steps,
    now,
    detail: "",
    elapsedMs: null,
    action: null,
    ready: false,
    leftOpen: 0,
    issues: [],
    ...more,
  });

  if (r.confirmedAt) {
    // Still open after confirming: the transaction (a later statement can bring
    // it; never for cash) and products to identify on the Products page.
    const still = progress?.stillOpen?.[r.id];
    const noTransaction = still ? still.transaction : !r.transactionId && !paidInCash(r.parsedJson);
    const products = still?.products ?? 0;
    const open = [
      ...(noTransaction ? ["no transaction"] : []),
      ...(products ? [`${products} product${products === 1 ? "" : "s"} to identify`] : []),
    ];
    if (!open.length) return row("confirmed", ["done", "done", "done", "done"], "Confirmed");
    return row("confirmed", ["done", "done", noTransaction ? "todo" : "done", "done"], `Confirmed, ${open.length === 1 ? open[0] : `${open.length} open`}`, {
      detail: [
        ...(noTransaction ? ["A later statement can still add its transaction"] : []),
        ...(products ? [`${open[open.length - 1]}: open them from the receipt or on Products`] : []),
      ].join(" · "),
      action: products ? "check" : null,
      leftOpen: open.length,
      issues: [...(noTransaction ? ["transaction"] : []), ...(products ? ["products"] : [])],
    });
  }
  if (r.uploadStatus === 4) {
    const reading = progress?.reading.find((x) => x.id === r.id);
    if (reading) {
      return row("waiting", ["done", "now", "todo", "todo"], readingFor(reading.elapsedMs), {
        elapsedMs: reading.elapsedMs,
        detail: reading.model ? `By ${reading.model}` : "",
      });
    }
    const place = progress?.waiting.indexOf(r.id) ?? -1;
    const model = progress?.waitingFor?.[r.id];
    return row("waiting", ["done", "todo", "todo", "todo"], place >= 0 ? `${ordinal(place + 1)} in line` : "Waiting to be read", {
      detail: model ? `Waiting for ${model}` : "",
    });
  }
  if (!r.parsed) {
    const stored = !!(r.remotePath || r.archivedPath);
    if (r.uploadStatus === 3 || r.parseError) {
      return row("failed", [stored ? "done" : "bad", stored ? "bad" : "todo", "todo", "todo"], stored ? "Could not be read" : "Upload failed", {
        detail: r.parseError ?? "",
        action: stored ? "read" : null,
        issues: ["unread"],
      });
    }
    if (stored) return row("waiting", ["done", "todo", "todo", "todo"], "Not read yet", { action: "read" });
    return r.uploadStatus === 1
      ? row("waiting", ["now", "todo", "todo", "todo"], "Uploading")
      : row("waiting", ["todo", "todo", "todo", "todo"], "Still on the phone");
  }

  const review = progress?.review[r.id];
  const failed = review?.failedChecks ?? [];
  const unmatched = review?.unmatchedLines ?? 0;
  const noStore = !r.storeId;
  const noTransaction = !r.transactionId && !paidInCash(r.parsedJson);
  const open = [
    ...(r.storeId ? [] : ["Unknown store"]),
    ...(r.transactionId || paidInCash(r.parsedJson) ? [] : ["No transaction"]),
    ...(unmatched ? [`${unmatched} line${unmatched === 1 ? "" : "s"} unmatched`] : []),
  ];
  const issues = [...failed.map(checkShort), ...open];
  const ready = !!review && issues.length === 0;
  const first = issues[0] ?? (ready ? "Ready to confirm" : "To review");
  return row(
    "review",
    ["done", failed.length ? "you" : "done", open.length ? "you" : "done", ready ? "you" : "todo"],
    issues.length > 1 ? `${first}, +${issues.length - 1} more` : first,
    {
      detail: [...failedChecks(failed), ...open].join(" · "),
      action: ready ? "confirm" : "check",
      ready,
      issues: [...failed.map((c) => (CHECK_SHORT[c.name] ? c.name : "check")), ...(noStore ? ["store"] : []), ...(noTransaction ? ["transaction"] : []), ...(unmatched ? ["lines"] : [])],
    },
  );
}

/** The day the receipt is from, `YYYY-MM-DD`; the day it was sent when the
 *  reading has none. */
function dayOf(r: Receipt): string {
  const printed = readReading(r.parsedJson)?.date?.slice(0, 10) ?? "";
  return /^\d{4}-\d{2}-\d{2}$/.test(printed) ? printed : new Date(r.createdAt).toISOString().slice(0, 10);
}

/** Every receipt's row: first what needs the user, then what the server is
 *  working on in its order, then the confirmed ones. Newest receipt first. */
export function receiptRows(items: Receipt[], progress: ReceiptProgress | null): ReceiptRow[] {
  const place = new Map((progress?.waiting ?? []).map((id, i) => [id, i]));
  const rank = (x: ReceiptRow): number => {
    if (x.stage === "failed") return 0;
    if (x.stage === "review") return x.ready ? 2 : 1;
    if (x.stage === "confirmed") return 6;
    if (x.elapsedMs !== null) return 3;
    return place.has(x.receipt.id) ? 4 : 5;
  };
  return items
    .map((r) => ({ row: receiptRow(r, progress), day: dayOf(r) }))
    .sort(
      (a, b) =>
        rank(a.row) - rank(b.row) ||
        (place.get(a.row.receipt.id) ?? 0) - (place.get(b.row.receipt.id) ?? 0) ||
        b.day.localeCompare(a.day),
    )
    .map((x) => x.row);
}

export function countStages(rows: ReceiptRow[]): Record<Stage, number> {
  const counts: Record<Stage, number> = { failed: 0, waiting: 0, review: 0, confirmed: 0 };
  for (const r of rows) counts[r.stage] += 1;
  return counts;
}

