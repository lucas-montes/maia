import type { ReceiptIssue } from "./api";

/* The words for what is wrong with a receipt (`maia::receipt_issues`). The
   server decides what an issue is; the list, the page, the Issue filter and the
   confirm dialog all say it with these. */

/** Every issue a receipt can have, for the filter: worst first. `unread` and
 *  `reread` are about reading it, not about the receipt. */
export const ISSUES: [code: string, words: string][] = [
  ["unread", "Could not be read"],
  ["merchant", "No shop name was read"],
  ["date", "Date is missing or wrong"],
  ["total", "No total was read"],
  ["currency", "No currency was read"],
  ["match_failed", "Matching failed"],
  ["lines_total", "Total is off"],
  ["line_prices", "Line prices are off"],
  ["vat", "VAT is off"],
  ["tax_id", "Tax number is wrong"],
  ["website", "Website is wrong"],
  ["vat_number", "VAT number is wrong"],
  ["store", "Unknown store"],
  ["transaction", "No transaction"],
  ["lines", "Lines without a product"],
  ["reread", "Last read failed"],
];

const WORDS = new Map(ISSUES);

const FIELDS: Record<string, string> = {
  tax_id: "tax number",
  payment_method: "payment",
  card_last4: "card digits",
  receipt_number: "receipt number",
  vat: "VAT",
};

/** What an issue is called, whatever is wrong exactly. */
export const issueName = (code: string): string => WORDS.get(code) ?? code.replace(/_/g, " ");

/** An issue in a few words. */
export function issueWords(i: ReceiptIssue): string {
  if (i.code === "lines" && i.count) return `${i.count} line${i.count === 1 ? "" : "s"} without a product`;
  if (i.code === "date") return i.severity === "blocking" && !i.detail ? "No date was read" : "Date looks wrong";
  if (i.code === "not_read") return `Not on the reading: ${(i.fields ?? []).map((f) => FIELDS[f] ?? f.replace(/_/g, " ")).join(", ")}`;
  return issueName(i.code);
}

/** An issue with what exactly does not agree. */
export const issueSentence = (i: ReceiptIssue): string => [issueWords(i), i.detail].filter(Boolean).join(": ");

/** The issues that ask something of the user: all but the ones that only inform. */
export const toSettle = (issues: ReceiptIssue[] | null | undefined): ReceiptIssue[] => (issues ?? []).filter((i) => i.severity !== "info");
