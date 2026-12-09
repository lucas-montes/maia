import { escapeHtml } from "../lib/dom";
import { button, type ButtonSpec } from "./parts";

export interface Field {
  name: string;
  label: string;
  /** Shown after the label: "kcal", "g per 100 g". */
  unit?: string;
  type?: "text" | "number" | "date" | "select" | "textarea" | "password";
  value?: string | number | null;
  required?: boolean;
  placeholder?: string;
  /** What the label cannot say, under the field. */
  hint?: string;
  /** A button beside the field, handled by the page. */
  button?: ButtonSpec;
  /** Numbers only: the least that is accepted. */
  min?: number;
  /** Selects only: value and words. */
  options?: [value: string, words: string][];
  /** A rule of the field's own: what is wrong, or null. */
  check?: (text: string) => string | null;
}

/** What a form holds once it is valid; an empty field is null. */
export type Values = Record<string, string | number | null>;
export type Errors = Record<string, string>;

/** A number as people type it: "4.20", "4,20", "1 200". */
export function parseNumber(text: string): number | null {
  const t = text.trim().replace(/[\s  ]/g, "").replace(",", ".");
  return /^[-+]?(\d+\.?\d*|\.\d+)$/.test(t) ? Number(t) : null;
}

export function readValues(fields: Field[], raw: Record<string, string>): { values: Values } | { errors: Errors } {
  const values: Values = {};
  const errors: Errors = {};
  for (const f of fields) {
    const text = (raw[f.name] ?? "").trim();
    const fail = (message: string): void => {
      errors[f.name] = message;
    };
    if (!text) {
      values[f.name] = null;
      if (f.required) fail(f.type === "select" ? "Choose one" : "Fill this in");
      continue;
    }
    const wrong = f.check?.(text);
    if (wrong) {
      fail(wrong);
    } else if (f.type === "number") {
      const n = parseNumber(text);
      if (n === null) fail("Enter a number, such as 4.20");
      else if (f.min !== undefined && n < f.min) fail(`Enter ${f.min} or more`);
      else values[f.name] = n;
    } else {
      values[f.name] = text;
    }
  }
  return Object.keys(errors).length ? { errors } : { values };
}

function control(f: Field, id: string, named: boolean): string {
  const value = escapeHtml(String(f.value ?? ""));
  const attributes = `id="${id}" name="${escapeHtml(f.name)}" aria-describedby="${id}-error"${named ? ` aria-label="${escapeHtml(fieldLabel(f))}"` : ""}`;
  if (f.type === "select") {
    const options = (f.options ?? []).map(
      ([v, words]) => `<option value="${escapeHtml(v)}"${v === String(f.value ?? "") ? " selected" : ""}>${escapeHtml(words)}</option>`,
    );
    return `<select class="ui-field" ${attributes}>${options.join("")}</select>`;
  }
  if (f.type === "textarea") return `<textarea class="ui-field" rows="4" ${attributes}>${value}</textarea>`;
  const kind = f.type === "date" ? `type="date"` : f.type === "password" ? `type="password" spellcheck="false"` : f.type === "number" ? `type="text" inputmode="decimal"` : `type="text"`;
  return `<input class="ui-field${f.type === "number" ? " ui-field-number" : ""}" ${kind} autocomplete="off"${f.placeholder ? ` placeholder="${escapeHtml(f.placeholder)}"` : ""} value="${value}" ${attributes} />`;
}

export function fieldLabel(f: Field): string {
  return f.unit ? `${f.label}, ${f.unit}` : f.label;
}

let forms = 0;

/** Fields with their labels above and room for an error below. */
export function fieldsHtml(fields: Field[]): string {
  const form = ++forms;
  return fields
    .map((f, i) => {
      const id = `ui-f${form}-${i}`;
      const input = f.button ? `<div class="ui-beside">${control(f, id, false)}${button(f.button)}</div>` : control(f, id, false);
      return `<div class="ui-labelled"><label for="${id}">${escapeHtml(fieldLabel(f))}</label>${input}${f.hint ? `<span class="ui-note">${escapeHtml(f.hint)}</span>` : ""}<span class="ui-error" id="${id}-error" data-error="${escapeHtml(f.name)}"></span></div>`;
    })
    .join("");
}

/** One field without its label, for a table cell under the column's title. */
export function cellField(f: Field): string {
  return control(f, `ui-f${++forms}`, true);
}

type Control = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;

function controls(root: ParentNode): Control[] {
  return [...root.querySelectorAll<Control>(".ui-field[name]")];
}

export function rawValues(root: ParentNode): Record<string, string> {
  return Object.fromEntries(controls(root).map((c) => [c.name, c.value]));
}

/** Marks what is wrong, or clears the marks, and goes to the first one. */
export function showErrors(root: ParentNode, errors: Errors): void {
  for (const c of controls(root)) c.toggleAttribute("aria-invalid", c.name in errors);
  root.querySelectorAll<HTMLElement>("[data-error]").forEach((e) => {
    e.textContent = errors[e.dataset.error ?? ""] ?? "";
  });
  controls(root).find((c) => c.name in errors)?.focus();
}
