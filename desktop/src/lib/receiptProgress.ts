import type { Receipt, ReceiptCheck, ReceiptProgress } from "./api";
import { failedChecks } from "./receiptPage";
import { readReading } from "./receiptReading";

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
}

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
    ...more,
  });

  if (r.confirmedAt) {
    // A later statement can still bring the transaction.
    return r.transactionId
      ? row("confirmed", ["done", "done", "done", "done"], "Confirmed")
      : row("confirmed", ["done", "done", "todo", "done"], "Confirmed, no transaction", {
          detail: "A later statement can still add its transaction",
        });
  }
  if (r.uploadStatus === 4) {
    const reading = progress?.reading.find((x) => x.id === r.id);
    if (reading) {
      return row("waiting", ["done", "now", "todo", "todo"], readingFor(reading.elapsedMs), { elapsedMs: reading.elapsedMs });
    }
    const place = progress?.waiting.indexOf(r.id) ?? -1;
    return row("waiting", ["done", "todo", "todo", "todo"], place >= 0 ? `${ordinal(place + 1)} in line` : "Waiting to be read");
  }
  if (!r.parsed) {
    const stored = !!(r.remotePath || r.archivedPath);
    if (r.uploadStatus === 3 || r.parseError) {
      return row("failed", [stored ? "done" : "bad", stored ? "bad" : "todo", "todo", "todo"], stored ? "Could not be read" : "Upload failed", {
        detail: r.parseError ?? "",
        action: stored ? "read" : null,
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
  const open = [
    ...(r.storeId ? [] : ["Unknown store"]),
    ...(r.transactionId ? [] : ["No transaction"]),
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

export const PAGE_SIZE = 25;

/** The rows of one page. A page past the end, as after confirming the last row
 *  of the last one, is the last page. */
export function pageOf<T>(rows: T[], page: number): { rows: T[]; page: number; pages: number; first: number } {
  const pages = Math.max(1, Math.ceil(rows.length / PAGE_SIZE));
  const current = Math.min(Math.max(1, page), pages);
  const start = (current - 1) * PAGE_SIZE;
  return { rows: rows.slice(start, start + PAGE_SIZE), page: current, pages, first: start + 1 };
}

/** The page numbers to offer: the ends and the current one's neighbours, with
 *  null for each gap. */
export function pageNumbers(page: number, pages: number): (number | null)[] {
  const shown = Array.from({ length: pages }, (_, i) => i + 1).filter(
    (n) => n === 1 || n === pages || Math.abs(n - page) <= 1,
  );
  return shown.flatMap((n, i) => {
    const skipped = n - (shown[i - 1] ?? 0) - 1;
    // A gap of one page is that page.
    return skipped === 0 ? [n] : skipped === 1 ? [n - 1, n] : [null, n];
  });
}
