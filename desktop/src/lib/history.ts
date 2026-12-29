import type { ViewId } from "./stores";
import type { ReceiptEffect } from "./api";
import { effectSentence } from "./receiptPage";

/* The history: what changed, who changed it and when, read from the server's
   event log (`maia_read::history`). These turn an entry into words. */

export interface Undo {
  method: "POST" | "DELETE" | "PUT";
  path: string;
}

export interface HistoryEntry {
  seq: number;
  id: string;
  at: number;
  kind: string;
  class: "change" | "signal";
  subjectTable: string | null;
  subjectId: string | null;
  subjectLabel: string | null;
  actorKind: "rule" | "model" | "user" | "system";
  actor: string | null;
  runId: string | null;
  suggestionId: string | null;
  before: Record<string, unknown> | null;
  after: Record<string, unknown> | null;
  data: Record<string, unknown> | null;
  undoneAt: number | null;
  otherTable: string | null;
  otherId: string | null;
  otherLabel: string | null;
  undo: Undo | null;
}

export interface HistoryPage {
  total: number;
  page: number;
  perPage: number;
  rows: HistoryEntry[];
  kinds: string[];
  models: string[];
}

export interface HistoryDetail {
  entry: HistoryEntry;
  with: HistoryEntry[];
}

/** What the history asks for; each one left out is any. */
export interface HistoryFilter {
  subject?: string;
  kind?: string;
  actor?: string;
  model?: string;
  from?: number;
  to?: number;
  class?: "change" | "signal" | "all";
  page?: number;
  perPage?: number;
}

/** The kinds of item, as the filter offers them: table, words, page. */
export const ITEM_KINDS: [table: string, words: string, view: ViewId | null][] = [
  ["receipts", "Receipt", "receipts"],
  ["products", "Product", "products"],
  ["ingredients", "Ingredient", "ingredients"],
  ["stores", "Store", "stores"],
  ["transactions", "Transaction", "transactions"],
  ["bank_statements", "Statement", "statements"],
  ["document_reads", "Statement file", null],
];

export const itemKindWords = (table: string | null): string => ITEM_KINDS.find(([t]) => t === table)?.[1] ?? "Item";

/** Where an item opens, when the app has a page for it. */
export function itemAddress(table: string | null, id: string | null): { view: ViewId; item: string } | null {
  const view = ITEM_KINDS.find(([t]) => t === table)?.[2];
  return view && id ? { view, item: id } : null;
}

/** The item's name, else what kind of item it is. */
export function itemLabel(e: HistoryEntry): string {
  return e.subjectLabel ?? (e.subjectTable === "receipts" ? "Receipt, shop not known" : itemKindWords(e.subjectTable));
}

const text = (v: unknown): string => (v === null || v === undefined || v === "" ? "" : typeof v === "string" ? v : JSON.stringify(v));

/** A field's name in words: `caloriesPer100g` → "calories per 100g". */
export function fieldWords(field: string): string {
  const words = field
    .replace(/_/g, " ")
    .replace(/([a-z])([A-Z0-9])/g, "$1 $2")
    .toLowerCase();
  return words.replace(/ id$/, "");
}

/** Bookkeeping in a change, not what the user would call a field. */
const HIDDEN_FIELDS = new Set(["existed"]);

/** The fields of a change: what each was and what it became, in the order
 *  they come, leaving out those that did not change. */
export function fieldRows(e: HistoryEntry): { field: string; before: string; after: string }[] {
  const before = e.before ?? {};
  const after = e.after ?? {};
  const fields = [...new Set([...Object.keys(before), ...Object.keys(after)])];
  // An id is shown by the name of the item it is, when the entry has it; else left out.
  const shown = (f: string, v: unknown): string | null => {
    if (!f.endsWith("Id") || v === null || v === undefined) return text(v);
    if (v === e.otherId) return e.otherLabel ?? null;
    if (v === e.subjectId) return e.subjectLabel ?? null;
    return null;
  };
  return fields
    .filter((f) => !HIDDEN_FIELDS.has(f) && JSON.stringify(before[f] ?? null) !== JSON.stringify(after[f] ?? null))
    .map((f) => ({ f, b: shown(f, before[f]), a: shown(f, after[f]) }))
    .filter(({ b, a }) => b !== null && a !== null)
    .map(({ f, b, a }) => ({ field: fieldWords(f), before: b!, after: a! }));
}

/** The other item, by name: "Milk", else what it is. */
const other = (e: HistoryEntry, fallback: string): string => (e.otherLabel ? `“${e.otherLabel}”` : fallback);

/** One line saying what happened, from the item's point of view. */
export function changeSentence(e: HistoryEntry): string {
  const data = e.data ?? {};
  switch (e.kind) {
    case "receipt.effect": {
      const effect = {
        kind: text(data.effect),
        targetTable: text(data.targetTable),
        targetId: text(data.targetId),
        targetLabel: e.otherLabel,
        before: e.before ?? {},
        after: e.after ?? {},
      } as ReceiptEffect;
      return effectSentence(effect);
    }
    case "receipt.linked":
      return `Linked to the transaction ${other(e, "")}`.trim();
    case "receipt.unlinked":
      return `Unlinked from the transaction ${other(e, "")}`.trim();
    case "receipt.confirmed":
      return "Confirmed";
    case "receipt.reopened":
      return "Reopened";
    case "receipt.deleted":
      return "Deleted";
    case "product.created":
      return "Created";
    case "product.merged":
      return `Merged “${text(e.after?.merged) || "another product"}” into it`;
    case "product.linked":
      return `Linked to the ingredient ${other(e, "")}`.trim();
    case "product.unlinked":
      return `Taken off the ingredient ${other(e, "")}`.trim();
    case "product.line_linked":
      return `A receipt line${data.printed ? ` “${text(data.printed)}”` : ""} put on it`;
    case "product.line_unlinked":
      return `A receipt line${data.printed ? ` “${text(data.printed)}”` : ""} taken off it`;
    case "ingredient.created":
      return "Created";
    case "ingredient.deleted":
      return "Deleted";
    case "transaction.added":
      return data.from === "statement" ? "Added from a statement" : "Added";
    case "statement.imported": {
      const n = Number(data.created ?? 0);
      return `Imported: ${n} ${n === 1 ? "entry" : "entries"} added`;
    }
    case "receipt.read":
    case "statement.read":
      return `Reading ended: ${readingWords(data)}`;
    default: {
      if (e.kind.endsWith(".changed")) {
        const fields = fieldRows(e).map((r) => r.field);
        return fields.length ? `Changed ${fields.join(", ")}` : "Changed";
      }
      return e.kind.replace(".", " ").replace(/_/g, " ");
    }
  }
}

function readingWords(data: Record<string, unknown>): string {
  if (data.passes === true) return "it passes the checks";
  const state = text(data.state).replace(/_/g, " ");
  return state || "it needs you";
}

/** Who made it: "You", "Rule", the model's name, "System". */
export function whoWords(e: HistoryEntry): string {
  switch (e.actorKind) {
    case "user":
      return "You";
    case "rule":
      return "Rule";
    case "model":
      return e.actor ?? "Model";
    default:
      return "System";
  }
}

/** Where it came from, when not from this computer: "on the phone". */
export function whereWords(e: HistoryEntry): string {
  const from = e.data?.from;
  if (from === "phone") return "on the phone";
  if (from === "openfoodfacts") return "from Open Food Facts";
  return "";
}

/** What Undo does, said before it is pressed. */
export function undoWords(e: HistoryEntry): string {
  if (e.kind === "product.linked") return "Takes the product off this ingredient. Its prices stay where they are.";
  if (e.kind !== "receipt.effect") return "";
  switch (e.data?.effect) {
    case "store_resolved":
      return "Puts the receipt back on the store it had before, remembers that it is not this store so matching does not put it there again, and takes back the details and names learned with it.";
    case "store_created":
      return "Takes the receipt off the store and removes the store. Refused while a price or another receipt uses it.";
    case "store_renamed":
      return "Gives the store back its old name.";
    case "store_filled":
      return "Gives the fields it filled their old values. Refused once one of them was edited.";
    case "alias_learned":
      return "Forgets that this name is this store.";
    case "product_alias_learned":
      return "Takes the product off this ingredient, back to the one it had before if any.";
    case "transaction_linked":
      return "Unlinks the receipt from this transaction and remembers the pair as wrong, so matching does not link them again. The transaction stays.";
    case "price_recorded":
      return "Removes the price it recorded (or restores the one that day had), forgets the name the line was learned under, and remembers this ingredient as wrong for the line.";
    default:
      return "Takes it back.";
  }
}

/** "Today 17:39", "Yesterday 21:03", "27 Dec 14:00", with the year when not this one. */
export function whenWords(at: number, now = Date.now()): string {
  const d = new Date(at);
  const time = d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const start = (ms: number): number => new Date(new Date(ms).getFullYear(), new Date(ms).getMonth(), new Date(ms).getDate()).getTime();
  const days = Math.round((start(now) - start(at)) / 86_400_000);
  if (days === 0) return `Today ${time}`;
  if (days === 1) return `Yesterday ${time}`;
  const sameYear = d.getFullYear() === new Date(now).getFullYear();
  return `${d.toLocaleDateString(undefined, { day: "numeric", month: "short", ...(sameYear ? {} : { year: "numeric" }) })} ${time}`;
}

/** The kinds of change of an item kind start with this: `product.`. */
export function kindPrefix(table: string): string {
  const own: Record<string, string> = { bank_statements: "statement.", document_reads: "statement." };
  return own[table] ?? `${table.replace(/s$/, "")}.`;
}

const KIND_WORDS: Record<string, string> = {
  "receipt.effect": "Receipt: matched",
  "receipt.linked": "Receipt: linked to a transaction",
  "receipt.unlinked": "Receipt: unlinked",
  "receipt.confirmed": "Receipt: confirmed",
  "receipt.reopened": "Receipt: reopened",
  "receipt.deleted": "Receipt: deleted",
  "product.created": "Product: created",
  "product.changed": "Product: changed",
  "product.merged": "Product: merged",
  "product.linked": "Product: linked to an ingredient",
  "product.unlinked": "Product: taken off an ingredient",
  "product.line_linked": "Product: a receipt line put on it",
  "product.line_unlinked": "Product: a receipt line taken off",
  "ingredient.created": "Ingredient: created",
  "ingredient.changed": "Ingredient: changed",
  "ingredient.deleted": "Ingredient: deleted",
  "transaction.added": "Transaction: added",
  "statement.imported": "Statement: imported",
  "receipt.read": "Receipt: reading ended",
  "statement.read": "Statement: reading ended",
};

/** A kind of change in words, for the filter: "Product: merged". */
export function kindWords(kind: string): string {
  if (KIND_WORDS[kind]) return KIND_WORDS[kind];
  const [subject, verb = ""] = kind.split(".");
  return `${subject.charAt(0).toUpperCase()}${subject.slice(1)}: ${verb.replace(/_/g, " ")}`;
}
