import type { MatchingPage, ReadState, ReadingAttempt, ReceiptCheck, ReceiptEffect, ReceiptFolderScan, StoreRecommendation } from "./api";

const CHECK_LABELS: Record<string, string> = {
  lines_total: "Total",
  line_prices: "Line prices",
  vat: "VAT",
  date: "Date",
  tax_id: "Tax number",
};

/** The checks that failed, as sentences: what does not add up in the reading. */
export function failedChecks(checks: ReceiptCheck[] | null | undefined): string[] {
  return (checks ?? [])
    .filter((c) => c.status === "failed")
    .map((c) => `${CHECK_LABELS[c.name] ?? c.name}: ${c.detail}`);
}

const FIELD_WORDS: Record<string, string> = {
  merchant: "shop",
  date: "date",
  total: "total",
  currency: "currency",
  tax_id: "tax number",
  payment_method: "payment",
  card_last4: "card digits",
  address: "address",
  vat: "VAT",
  receipt_number: "receipt number",
  lines: "lines",
};

/** What the current reading misses, as one sentence; "" when nothing. The
 *  failed checks are said apart. */
export function missingSentence(page: MatchingPage | null): string {
  const report = page?.completeness?.report;
  if (!report) return "";
  const words = (keys: string[]): string => keys.map((k) => FIELD_WORDS[k] ?? k.replace(/_/g, " ")).join(", ");
  const parts = [
    report.missingKey.length ? `Not read: ${words(report.missingKey)}.` : "",
    report.missing.length ? `Not on the reading: ${words(report.missing)}.` : "",
  ].filter(Boolean);
  if (!parts.length) return "";
  if (page?.completeness?.incomplete && betterModelOffer(page)) parts.push("A better model may read more.");
  return parts.join(" ");
}

/** The label of the button that reads the receipt with a better model, or
 *  null when none is set up. */
export function betterModelOffer(page: MatchingPage | null): string | null {
  const e = page?.escalation;
  if (!e || e.mode === "off" || !e.models.length) return null;
  return e.models.length === 1 ? `Read with ${e.models[0].id}` : "Read with a better model";
}

/** What a model is doing with a document, from the server's state machine;
 *  "" when none is at work. */
export function readingNote(state: ReadState | null | undefined, model: string | null): string {
  switch (state) {
    case "queued":
      return "Waiting for its turn to be read.";
    case "reading":
      return "Being read.";
    case "escalating":
      return "The first reading missed too much: a better model is reading it too. Both readings are kept.";
    case "rereading":
      return `${model ?? "A better model"} is reading it again. Both readings are kept.`;
    default:
      return "";
  }
}

/** Whether there is another reading to compare the current one with. */
export function otherReadings(page: MatchingPage | null): boolean {
  const ok = (page?.readings ?? []).filter((a) => a.outcome === "ok").length;
  return ok >= 2 || (ok >= 1 && !!page?.corrected);
}

/** One attempt in short: how it went, how long it took, what it used. */
export function attemptSummary(a: ReadingAttempt): string {
  const failed = failedChecks(a.checks).length;
  const result =
    a.outcome === "ok"
      ? failed
        ? `read, ${failed} check${failed === 1 ? "" : "s"} failed`
        : "read"
      : a.outcome.replace(/_/g, " ");
  const tokens =
    a.inputTokens === null && a.outputTokens === null ? null : `${a.inputTokens ?? "?"} in / ${a.outputTokens ?? "?"} out tokens`;
  return [result, `${(a.durationMs / 1000).toFixed(1)} s`, tokens].filter(Boolean).join(" · ");
}

/** What a folder import leaves out, as short notes. */
export function folderLeftovers(scan: ReceiptFolderScan): string[] {
  const shown = scan.unusable.slice(0, 3).join(", ");
  const more = scan.unusable.length > 3 ? ` and ${scan.unusable.length - 3} more` : "";
  return [
    ...(scan.duplicates ? [`${scan.duplicates} already imported or duplicated, skipped`] : []),
    ...(scan.unusable.length ? [`${scan.unusable.length} too large or unreadable, skipped (${shown}${more})`] : []),
  ];
}

/** Where "Open" goes for an effect: a view, and the row to show there. */
export interface OpenTarget {
  view: "stores" | "transactions" | "ingredients";
  id: string;
}

/** One line saying what an effect did, from the receipt's point of view. */
export function effectSentence(e: ReceiptEffect): string {
  const label = e.targetLabel ?? e.targetId;
  const str = (k: string): string => {
    const v = e.after[k] ?? e.before[k];
    return typeof v === "string" ? v : "";
  };
  switch (e.kind) {
    case "store_resolved":
      return `Put on store ${label}`;
    case "store_created":
      return `Created store ${label}`;
    case "store_renamed":
      return `Renamed store “${String(e.before.name ?? "")}” → “${String(e.after.name ?? "")}”`;
    case "store_filled": {
      const fields = Object.keys(e.after).map((k) => k.replace(/_/g, " "));
      return `Filled ${label}: ${fields.join(", ")}`;
    }
    case "alias_learned":
      return `Learned that “${str("merchant") || e.targetId}” is this store`;
    case "transaction_linked":
      return `Linked to ${label}`;
    case "price_recorded":
      return `Recorded price ${label}${str("printed") ? ` from “${str("printed")}”` : ""}`;
    case "product_alias_learned":
      return `Learned that “${str("printed")}” is this ingredient at this store`;
    default:
      return `${e.kind} ${label}`;
  }
}

/** What can be undone along with deleting a receipt. Prices are ticked: they
 *  are this receipt's data. Stores and learned names are not: they are usually
 *  still right, and later receipts use them. The receipt's own store and
 *  transaction link go with it, so they are not a choice. */
export function deletionChoices(effects: ReceiptEffect[]): { id: string; label: string; checked: boolean }[] {
  const order = ["price_recorded", "product_alias_learned", "alias_learned", "store_filled", "store_renamed", "store_created"];
  return effects
    .filter((e) => e.undoneAt === null && e.targetLive && order.includes(e.kind))
    .sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind))
    .map((e) => ({ id: e.id, label: effectSentence(e), checked: e.kind === "price_recorded" }));
}

/** Where an effect's target lives in the app, if it can be opened. */
export function openTarget(e: ReceiptEffect): OpenTarget | null {
  if (!e.targetLive) return null;
  switch (e.targetTable) {
    case "stores":
      return { view: "stores", id: e.targetId };
    case "transactions":
      return { view: "transactions", id: e.targetId };
    case "ingredient_prices": {
      const ingredient = e.after.ingredientId;
      return typeof ingredient === "string" ? { view: "ingredients", id: ingredient } : null;
    }
    case "store_aliases": {
      const store = e.after.storeId;
      return typeof store === "string" ? { view: "stores", id: store } : null;
    }
    default:
      return null;
  }
}

/** Effects that are still in force, oldest first, and the undone ones apart. */
export function splitEffects(effects: ReceiptEffect[]): { live: ReceiptEffect[]; undone: ReceiptEffect[] } {
  return {
    live: effects.filter((e) => e.undoneAt === null),
    undone: effects.filter((e) => e.undoneAt !== null),
  };
}

/** What still needs a decision on this receipt, as short phrases. */
export function openItems(page: MatchingPage, cash = false): string[] {
  if (!page.read) return ["not read yet"];
  const out: string[] = [];
  if (!page.store) out.push("no store");
  if (page.recommendations.some((r) => r.kind === "rename")) out.push("store could be renamed");
  if (!page.transactionId && !cash) out.push("no transaction");
  const unmatched = page.lines.filter((l) => l.kind === "product" && !l.matched).length;
  if (unmatched) out.push(`${unmatched} line${unmatched === 1 ? "" : "s"} unmatched`);
  return out;
}

/** What a confirmation should mention first: failed checks, then what is open. */
export function beforeConfirming(page: MatchingPage, cash = false): string[] {
  return [...failedChecks(page.checks), ...openItems(page, cash)];
}

/** A recommendation as the sentence its button stands next to. */
export function recommendationSentence(r: StoreRecommendation): string {
  switch (r.kind) {
    case "rename":
      return `“${r.current}” is named only by its brand; this receipt says it is “${r.proposed}”.`;
    case "newStore":
      return r.conflictsWith
        ? `This shop is not ${r.conflictsWith.name} (${[r.country, r.taxId].filter(Boolean).join(", ") || "another shop"}). Create “${r.proposed}”?`
        : `No store fits. Create “${r.proposed}”?`;
    case "sameStore":
      return `Looks like ${r.store.name}${r.store.country ? ` (${r.store.country})` : ""}.`;
  }
}

/** The badge text for who decided. */
export function sourceBadge(source: string | null): string {
  switch (source) {
    case "auto":
      return "auto";
    case "ai":
      return "AI";
    case "manual":
      return "you";
    default:
      return "";
  }
}
