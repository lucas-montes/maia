import type { MailAccounts, MailProvider, ModelStatus, SettingsData, SyncInfo } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { button, type ButtonSpec, type State } from "../../ui/parts";

/** What the sections are drawn from. */
export interface Data {
  settings: SettingsData;
  sync: SyncInfo | null;
  /** Null when the server did not answer. */
  mail: MailAccounts | null;
  /** Each model's health and load; null when the server did not answer. */
  health?: ModelStatus[] | null;
}

/** What is going on on the page. */
export interface Ui {
  /** The sync key is readable. */
  keyShown: boolean;
  /** How testing each model went. */
  results: Record<string, [State, string]>;
  /** A sign-in under way in the browser. */
  waiting: MailProvider | null;
  /** The pairing code, once drawn. */
  code: string;
}

export interface Status {
  words: string;
  /** Needs the user, or went wrong. */
  state?: "waiting" | "failed";
}

export interface Section {
  title: string;
  lead: string;
  status: (d: Data) => Status;
  html: (d: Data, ui: Ui) => string;
}

export interface Secret {
  label: string;
  /** Under the label. */
  sub?: string;
  /** Where it goes in the secrets file, e.g. `models.gemini-flash`. */
  key: string;
  isSet: boolean;
  /** Works without one, so a missing one is nothing to point out. */
  optional?: boolean;
  /** Under the value. */
  hint?: string;
  buttons?: ButtonSpec[];
  /** Instead of "Set". */
  value?: string;
  /** The model this is the key of. */
  model?: string;
}

/** A titled part of a section: what it is on the left, its rows beside it. */
export function strip(title: string, note: string, body: string): string {
  return `<section class="set-strip"><header><h3>${escapeHtml(title)}</h3>${note ? `<p>${escapeHtml(note)}</p>` : ""}</header><div>${body}</div></section>`;
}

export interface Row {
  label: string;
  sub?: string;
  value: string;
  state?: State;
  hint?: string;
  buttons?: ButtonSpec[];
  /** HTML at the end of the row. */
  end?: string;
}

const small = (text?: string): string => (text ? `<small>${escapeHtml(text)}</small>` : "");

export function row({ label, sub, value, state, hint, buttons = [], end = "" }: Row): string {
  return `<div class="set-row"><span>${escapeHtml(label)}${small(sub)}</span><span><span${state ? ` class="ui-state-${state}"` : ""}>${escapeHtml(value)}</span>${small(hint)}</span><span class="ui-actions">${buttons.map(button).join("")}${end}</span></div>`;
}

/** The name of a NixOS option, which copies itself. */
export function option(name: string): string {
  return `<button type="button" class="set-option" data-action="copy" data-copy="option:${escapeHtml(name)}" title="Copy services.maia.${escapeHtml(name)}">${escapeHtml(name)}</button>`;
}

/** A value as running, and the option that sets it. */
export function nixRow(label: string, value: unknown, name: string, hint?: string): string {
  const missing = value === null || value === undefined || value === "";
  return row({ label, value: missing ? "Module default" : String(value), hint, end: option(name) });
}

export const nixNote = `<p class="set-foot">The names on the right are set in Nix, under services.maia. Click one to copy it.</p>`;

function result(model: string | undefined, ui: Ui): string {
  if (!model) return "";
  const [state, words] = ui.results[model] ?? ["busy", ""];
  return `<small class="ui-state-${state}" data-result="${escapeHtml(model)}" aria-live="polite">${escapeHtml(words)}</small>`;
}

/** Whether a secret is set, and where it goes in the secrets file. */
export function secretRow(s: Secret, ui: Ui): string {
  const [words, state]: [string, State | ""] = s.isSet
    ? [s.value ?? "Set", s.value ? "" : "done"]
    : [s.model && s.optional ? "No key needed" : "Not set", s.optional ? "busy" : "waiting"];
  const hint = [s.hint, `In the secrets file: ${s.key}`].filter(Boolean).join(". ");
  return `<div class="set-row"><span>${escapeHtml(s.label)}${small(s.sub)}</span>
    <span><span${state ? ` class="ui-state-${state}"` : ""}>${escapeHtml(words)}</span>${small(hint)}${result(s.model, ui)}</span>
    <span class="ui-actions">${(s.buttons ?? []).map(button).join("")}</span></div>`;
}

/** Where the secrets are, and how a change to them takes effect. */
export function secretsNote(d: Data): string {
  return `<p class="set-foot">Secrets are read from ${escapeHtml(d.settings.secretsFile)}. Edit it, then run sudo systemctl restart maia and reopen this app.</p>`;
}
