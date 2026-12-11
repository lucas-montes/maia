import { api } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { correctionOf, draftOf, KINDS, sums, UNITS, type Draft } from "../../lib/receiptEdit";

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

/** What a line is, as the form says it. */
export const KIND_WORDS: Record<string, string> = { product: "something sold", deposit: "a deposit", bag: "a bag", fee: "a fee", other: "something else" };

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
    select(at("kind"), l.kind, KINDS.map((k): [string, string] => [k, KIND_WORDS[k] ?? k]), "This line is")
  );
}

/** Whether the lines make the total, in words. */
export function sumHtml(draft: Draft): string {
  const s = sums(draft);
  return s.agree
    ? `<span class="ui-state-done">The lines add up to the total, ${s.total.toFixed(2)}</span>`
    : `<span class="ui-state-waiting">The lines make ${s.lines.toFixed(2)}, the total is ${s.total.toFixed(2)}</span>`;
}
