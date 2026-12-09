import { api } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { correctionOf, draftOf, emptyLine, KINDS, sums, UNITS, type Draft } from "../../lib/receiptEdit";
import { button } from "../../ui/parts";

/* Correcting what was read: one line where it stands, or the whole reading. Both are
   the same draft, sent whole; the server works out what follows from it. */

export interface Corrector {
  draft: Draft;
  changed: () => boolean;
  /** Sends the correction; the message says why it was not taken, null when it was. */
  save: () => Promise<string | null>;
  /** Takes over a control's value. */
  type: (control: HTMLInputElement | HTMLSelectElement) => void;
}

/** Null when the stored reading cannot be read as JSON. */
export function startCorrection(receiptId: string, stored: string): Corrector | null {
  let draft: Draft;
  try {
    draft = draftOf(stored);
  } catch {
    return null;
  }
  const before = JSON.stringify(draft);
  return {
    draft,
    changed: () => JSON.stringify(draft) !== before,
    save: async () => {
      const out = correctionOf(stored, draft);
      if ("error" in out) return out.error;
      try {
        const res = await api.matchingRequest("PUT", `/receipt-pictures/${encodeURIComponent(receiptId)}/reading`, out.correction);
        return res.success ? null : (res.error ?? "The server did not take the correction");
      } catch (e) {
        return String(e);
      }
    },
    type: (control) => {
      const [key, i, part] = control.dataset.path?.split(".") ?? [];
      if (!key) return;
      if (part === undefined) (draft as unknown as Record<string, string>)[key] = control.value;
      else (draft[key as "lines" | "discounts"][Number(i)] as unknown as Record<string, string>)[part] = control.value;
    },
  };
}

function input(path: string, value: string, label: string, type = "text"): string {
  return `<label class="ui-labelled">${label}<input class="ui-field" type="${type}" autocomplete="off" data-path="${path}" value="${escapeHtml(value)}" /></label>`;
}

function select(path: string, value: string, options: [string, string][], label: string): string {
  return `<label class="ui-labelled">${label}<select class="ui-field" data-path="${path}">${options.map(([v, words]) => `<option value="${v}"${v === value ? " selected" : ""}>${words}</option>`).join("")}</select></label>`;
}

const same = (values: string[]): [string, string][] => values.map((v) => [v, v]);

/** The fields of line `i` of the draft. */
export function lineFields(draft: Draft, i: number): string {
  const l = draft.lines[i];
  const at = (part: string): string => `lines.${i}.${part}`;
  return (
    input(at("name"), l.name, "Name") +
    input(at("quantity"), l.quantity, "Quantity") +
    select(at("unit"), l.unit, [["", "None"], ...same(UNITS)], "Unit") +
    input(at("unitPrice"), l.unitPrice, "Unit price") +
    input(at("discount"), l.discount, "Discount") +
    input(at("price"), l.price, "Price") +
    select(at("kind"), l.kind, same(KINDS), "Kind")
  );
}

/** Whether the lines make the total, in words. */
export function sumHtml(draft: Draft): string {
  const s = sums(draft);
  return s.agree
    ? `<span class="ui-state-done">The lines add up to the total, ${s.total.toFixed(2)}</span>`
    : `<span class="ui-state-waiting">The lines make ${s.lines.toFixed(2)}, the total is ${s.total.toFixed(2)}</span>`;
}

/** The whole reading as a form. Save and Cancel are at the top of the page. */
export function readingForm(draft: Draft): string {
  return `<div class="rv-form">
    <h2>The receipt</h2>
    <div class="rv-edit">${input("merchant", draft.merchant, "Shop's legal name")}${input("brand", draft.brand, "Brand")}${input("country", draft.country, "Country")}${input("day", draft.day, "Date", "date")}</div>
    <div class="rv-edit">${input("taxId", draft.taxId, "Tax number")}${select("taxIdKind", draft.taxIdKind, [["", "Not printed"], ["oib", "OIB"], ["siret", "SIRET"], ["siren", "SIREN"], ["vat", "VAT"], ["other", "Other"]], "Kind of number")}</div>
    <div class="rv-edit">${input("total", draft.total, "Total")}${input("currency", draft.currency, "Currency")}${select("paymentMethod", draft.paymentMethod, [["", "Not printed"], ["card", "Card"], ["cash", "Cash"], ["other", "Other"]], "Paid by")}${input("cardLast4", draft.cardLast4, "Card's last 4 digits")}</div>
    <h2>Lines</h2>
    ${draft.lines.map((_, i) => `<div class="rv-edit">${lineFields(draft, i)}${button({ label: "Remove", kind: "danger", action: "remove-line", data: { i: String(i) } })}</div>`).join("")}
    <div class="ui-actions">${button({ label: "Add a line", action: "add-line" })}</div>
    <h2>Discounts on the whole receipt</h2>
    ${draft.discounts.map((d, i) => `<div class="rv-edit">${input(`discounts.${i}.description`, d.description, "Discount")}${input(`discounts.${i}.amount`, d.amount, "Amount taken off")}${button({ label: "Remove", kind: "danger", action: "remove-discount", data: { i: String(i) } })}</div>`).join("")}
    <div class="ui-actions">${button({ label: "Add a discount", action: "add-discount" })}</div>
    <p class="rv-sum" data-slot="sum" aria-live="polite">${sumHtml(draft)}</p>
    <p class="ui-note">Prices, the shop and an automatic payment follow what you change. Your own choices stay.</p>
  </div>`;
}

/** The form's own buttons; true when the form has to be drawn again. */
export function editRows(draft: Draft, action: string, i: number): boolean {
  if (action === "add-line") draft.lines.push(emptyLine());
  else if (action === "remove-line") draft.lines.splice(i, 1);
  else if (action === "add-discount") draft.discounts.push({ description: "", amount: "" });
  else if (action === "remove-discount") draft.discounts.splice(i, 1);
  else return false;
  return true;
}
