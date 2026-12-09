import type { StatementLine, StatementSummary } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";

/* How statements and their entries are put into words. */

export const STATUS_LABELS: Record<string, string> = {
  staged: "staged",
  partial: "partially imported",
  imported: "imported",
  ignored: "ignored",
  error: "parse error",
};

export function statusBadge(status: string): string {
  switch (status) {
    case "imported":
      return "badge-ok";
    case "partial":
      return "badge-warn";
    case "error":
      return "badge-err";
    case "ignored":
      return "badge-muted";
    default:
      return "badge-muted";
  }
}

export function money(amount: number, currency: string): string {
  const value = Math.abs(amount).toFixed(2);
  return `${amount < 0 ? "−" : ""}${value} ${currency}`;
}

export function lineStatusBadge(line: StatementLine): string {
  switch (line.status) {
    case "imported":
      return `<span class="badge badge-ok">imported</span>`;
    case "duplicate":
      return `<span class="badge badge-warn" title="Already staged from another statement">duplicate</span>`;
    case "skipped":
      return `<span class="badge badge-muted">skipped</span>`;
    case "informational":
      return `<span class="badge badge-muted">info</span>`;
    case "error":
      return `<span class="badge badge-err" title="${escapeHtml(line.importError ?? "")}">error</span>`;
    default:
      return "";
  }
}

export function statementTitle(s: Pick<StatementSummary, "institution" | "accountName">): string {
  return `${s.institution} · ${s.accountName}`;
}

/** The final path segment of a dropped file's path, for display. */
export function basename(path: string): string {
  return path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? path;
}

/** `2026-02` for an entry's date, for the month subheadings. */
export function monthOf(postedAt: number): string {
  const date = new Date(postedAt);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}`;
}
