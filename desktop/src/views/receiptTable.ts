import { escapeHtml } from "../lib/dom";
import { readReading } from "../lib/receiptReading";
import { countStages, pageNumbers, pageOf, STEPS, type ReceiptRow, type Stage, type StepState } from "../lib/receiptProgress";

export type StageFilter = Stage | "all";

const STAGES: { stage: Stage; label: string; color: string; hint: string }[] = [
  { stage: "failed", label: "Failed", color: "bg-err-400", hint: "Receipts no model could read" },
  { stage: "waiting", label: "Waiting", color: "bg-accent-600", hint: "Receipts being read, or waiting for their turn" },
  { stage: "review", label: "To review", color: "bg-warn-400", hint: "Receipts that were read and that you have not confirmed yet" },
  { stage: "confirmed", label: "Confirmed", color: "bg-ok-600", hint: "Receipts you checked and confirmed" },
];

const DOT: Record<StepState, { cls: string; says: string }> = {
  done: { cls: "border-ok-400 bg-ok-400", says: "done" },
  now: { cls: "border-accent-400", says: "in progress" },
  you: { cls: "border-warn-400", says: "needs you" },
  bad: { cls: "border-err-400 bg-err-400", says: "failed" },
  todo: { cls: "border-surface-600", says: "not yet" },
};

function stepCells(steps: StepState[]): string {
  const line = (on: boolean, hidden: boolean): string =>
    `<span class="h-0.5 flex-1 ${hidden ? "" : on ? "bg-ok-400" : "bg-surface-700"}"></span>`;
  return steps
    .map((s, i) => {
      const says = `${STEPS[i]}: ${DOT[s].says}`;
      return `<td class="p-0"><div class="flex items-center">
        ${line(steps[i - 1] === "done", i === 0)}
        <span class="h-3.5 w-3.5 shrink-0 rounded-full border-2 ${DOT[s].cls}" role="img" aria-label="${says}" title="${says}"></span>
        ${line(s === "done", i === steps.length - 1)}
      </div></td>`;
    })
    .join("");
}

function nowColor(row: ReceiptRow): string {
  if (row.stage === "failed") return "text-err-400";
  if (row.stage === "review") return row.ready ? "text-ok-400" : "text-warn-400";
  return row.elapsedMs !== null ? "text-accent-400" : "text-ink-400";
}

function actionHtml(row: ReceiptRow): string {
  const id = escapeHtml(row.receipt.id);
  switch (row.action) {
    case "confirm":
      return `<button class="btn btn-primary btn-xs" type="button" data-action="confirm-receipt" data-receipt-id="${id}" title="Lock this receipt and file its picture in the archive folder">Confirm</button>`;
    case "read":
      return `<button class="btn btn-secondary btn-xs" type="button" data-action="reparse-receipt" data-receipt-id="${id}" title="Send the picture to the AI model">${row.stage === "failed" ? "Read again" : "Read"}</button>`;
    case "check":
      return `<button class="btn btn-ghost btn-xs" type="button" data-action="open-receipt" data-receipt-id="${id}" title="Open this receipt to check it">Check</button>`;
    default:
      return "";
  }
}

function dayLabel(date: string | null): string {
  const day = date?.slice(0, 10) ?? "";
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) return date ?? "";
  const d = new Date(`${day}T12:00:00`);
  if (Number.isNaN(d.getTime())) return day;
  const year = d.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", year });
}

function rowHtml(row: ReceiptRow, number: number, receivedAt: number): string {
  const r = row.receipt;
  const reading = readReading(r.parsedJson);
  // Ids of pictures sent together start alike, so an unread one goes by its time.
  const name = reading?.merchant ?? `Sent ${new Date(r.createdAt).toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" })}`;
  const total =
    reading && reading.total !== null
      ? `${reading.total.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })} ${reading.currency ?? ""}`
      : "";
  const since = row.elapsedMs === null ? "" : ` data-reading-since="${receivedAt - row.elapsedMs}"`;
  return `
    <tr class="h-11 cursor-pointer border-t border-base-300 hover:bg-base-200/60" data-receipt-id="${escapeHtml(r.id)}">
      <td class="pl-4 pr-2 text-right text-xs tabular-nums text-ink-400">${number}</td>
      <td class="truncate px-2"><button class="max-w-full cursor-pointer truncate align-middle text-ink-100" type="button" data-action="open-receipt" data-receipt-id="${escapeHtml(r.id)}" title="${escapeHtml(name)}">${escapeHtml(name)}</button></td>
      <td class="truncate px-2 text-ink-400">${escapeHtml(dayLabel(reading?.date ?? null))}</td>
      <td class="truncate px-2 text-right tabular-nums text-ink-200">${escapeHtml(total)}</td>
      ${stepCells(row.steps)}
      <td class="truncate pl-4 pr-2 ${nowColor(row)}" title="${escapeHtml(row.detail || row.now)}"${since}>${escapeHtml(row.now)}</td>
      <td class="pr-3 text-right">${actionHtml(row)}</td>
    </tr>`;
}

function pagerHtml(page: number, pages: number, first: number, shown: number, total: number): string {
  const button = (label: string, to: number, hint: string, more = ""): string =>
    `<button class="btn btn-ghost btn-xs" type="button" data-action="receipts-page" data-page="${to}" title="${hint}" ${more}>${label}</button>`;
  return `
    <div class="flex shrink-0 flex-wrap items-center justify-between gap-2 text-sm text-ink-400">
      <span>${first}–${first + shown - 1} of ${total}</span>
      ${
        pages > 1
          ? `<nav class="flex items-center gap-1" aria-label="Pages">
        ${button("Previous", page - 1, "Previous page", page === 1 ? "disabled" : "")}
        ${pageNumbers(page, pages)
          .map((n) =>
            n === null
              ? `<span class="px-1">…</span>`
              : n === page
                ? `<button class="btn btn-primary btn-xs" type="button" data-action="receipts-page" data-page="${n}" title="Page ${n}" aria-current="page">${n}</button>`
                : button(String(n), n, `Page ${n}`),
          )
          .join("")}
        ${button("Next", page + 1, "Next page", page === pages ? "disabled" : "")}
      </nav>`
          : ""
      }
    </div>`;
}

/** The share of each stage, and under it the filters, with `actions` beside them. */
export function stagesHtml(rows: ReceiptRow[], filter: StageFilter, actions: string): string {
  const counts = countStages(rows);
  const button = (stage: StageFilter, label: string, n: number, hint: string, swatch = ""): string =>
    `<button class="btn btn-sm ${filter === stage ? "btn-primary" : "btn-ghost"}" type="button" aria-pressed="${filter === stage}" data-action="filter-receipts" data-stage="${stage}" title="${hint}">${swatch}${label} (${n})</button>`;
  return `
    ${
      rows.length
        ? `<div class="flex h-3 shrink-0 gap-0.5" role="img" aria-label="${STAGES.map((s) => `${counts[s.stage]} ${s.label.toLowerCase()}`).join(", ")}">
      ${STAGES.filter((s) => counts[s.stage])
        .map((s) => `<div class="min-w-1.5 rounded-sm ${s.color}" style="flex: ${counts[s.stage]} 1 0" title="${s.label}: ${counts[s.stage]}"></div>`)
        .join("")}
    </div>`
        : ""
    }
    <div class="flex shrink-0 flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap gap-2">
      ${button("all", "All", rows.length, "Every receipt")}
      ${STAGES.map((s) => button(s.stage, s.label, counts[s.stage], s.hint, `<span class="h-2.5 w-2.5 rounded-sm ${s.color}"></span>`)).join("")}
      </div>
      ${actions}
    </div>`;
}

const EMPTY: Record<StageFilter, string> = {
  all: "No receipts captured yet.",
  failed: "No failed receipts.",
  waiting: "Nothing is waiting to be read.",
  review: "Nothing to review.",
  confirmed: "No confirmed receipts yet.",
};

/** One page of receipts, each with its way from picture to confirmed. Only the
 *  rows scroll. `receivedAt` is when the server said how long it has been
 *  reading. */
export function tableHtml(rows: ReceiptRow[], filter: StageFilter, wanted: number, receivedAt: number): string {
  const filtered = filter === "all" ? rows : rows.filter((r) => r.stage === filter);
  if (!filtered.length) return `<div class="p-4 text-center text-sm text-ink-400">${EMPTY[filter]}</div>`;
  const { rows: shown, page, pages, first } = pageOf(filtered, wanted);
  const head = (label: string, cls: string): string => `<th class="sticky top-0 z-10 bg-base-100 py-2.5 font-medium ${cls}" scope="col">${label}</th>`;
  return `
    <div class="min-h-0 flex-1 overflow-auto rounded-box border border-base-300 bg-base-100" data-receipt-scroll>
      <table class="w-full min-w-[60rem] table-fixed border-collapse text-sm">
        <thead class="text-left text-xs text-ink-400"><tr>
          ${head("No.", "w-[5%] pl-3 pr-2 text-right")}
          ${head("Receipt", "w-[18%] px-2")}
          ${head("Date", "w-[8%] px-2")}
          ${head("Total", "w-[12%] px-2 text-right")}
          ${STEPS.map((s) => head(s, "w-[7%] text-center")).join("")}
          ${head("Now", "w-[19%] pl-4 pr-2")}
          ${head(`<span class="sr-only">Action</span>`, "w-[10%]")}
        </tr></thead>
        <tbody>${shown.map((r, i) => rowHtml(r, first + i, receivedAt)).join("")}</tbody>
      </table>
    </div>
    ${pagerHtml(page, pages, first, shown.length, filtered.length)}`;
}
