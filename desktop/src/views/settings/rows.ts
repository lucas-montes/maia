import type { MailAccounts, MailProvider, SecretsPatch, SettingsData, SyncInfo } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { button, type ButtonSpec, type State } from "../../ui/parts";

/** What the sections are drawn from. */
export interface Data {
  settings: SettingsData;
  sync: SyncInfo | null;
  /** Null when the server did not answer. */
  mail: MailAccounts | null;
}

/** What is going on on the page. */
export interface Ui {
  /** The id of the secret being typed. */
  editing: string | null;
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
  /** Every secret that is entered in this section. */
  secrets?: (d: Data) => Secret[];
  html: (d: Data, ui: Ui) => string;
}

export interface Secret {
  id: string;
  label: string;
  /** Under the label. */
  sub?: string;
  isSet: boolean;
  /** Works without one, so a missing one is nothing to point out. */
  optional?: boolean;
  /** Under the value. */
  hint?: string;
  /** More buttons, before Add or Replace. */
  buttons?: ButtonSpec[];
  /** Instead of "Saved". */
  value?: string;
  /** Beside the field while it is open. */
  editButtons?: ButtonSpec[];
  /** The model this is the key of. */
  model?: string;
  /** Can be read while typing: an ID is no secret. */
  plain?: boolean;
  check?: (text: string) => string | null;
  patch: (text: string) => SecretsPatch;
  /** The server reads it when it needs it, so no restart is asked for. It may
   *  also stay empty: only a service someone uses has to be registered. */
  live?: boolean;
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

/** Whether a secret is saved; Add or Replace turns the row into its field. */
export function secretRow(s: Secret, ui: Ui): string {
  const id = escapeHtml(s.id);
  const name = `<span>${escapeHtml(s.label)}${small(s.sub)}</span>`;
  if (ui.editing === s.id) {
    return `<form class="set-row" data-secret="${id}" novalidate>${name}
      <span><input class="ui-field" name="secret" type="${s.plain ? "text" : "password"}" autocomplete="off" spellcheck="false" aria-label="${escapeHtml(s.label)}" aria-describedby="secret-error" placeholder="${s.isSet ? "Paste the new one" : "Paste it here"}" /><span class="ui-error" id="secret-error" role="alert"></span>${result(s.model, ui)}</span>
      <span class="ui-actions">${(s.editButtons ?? []).map(button).join("")}${button({ label: "Cancel", action: "cancel" })}${button({ label: "Save", kind: "main", submit: true })}</span></form>`;
  }
  const [words, state]: [string, State | ""] = s.isSet
    ? [s.value ?? (s.model ? "Key saved" : "Saved"), s.value ? "" : "done"]
    : [s.model ? (s.optional ? "No key needed" : "No key") : "Not set", s.optional || s.live ? "busy" : "waiting"];
  return `<div class="set-row" data-secret="${id}">${name}
    <span><span${state ? ` class="ui-state-${state}"` : ""}>${escapeHtml(words)}</span>${small(s.hint)}${result(s.model, ui)}</span>
    <span class="ui-actions">${(s.buttons ?? []).map(button).join("")}${button({ label: s.isSet ? "Replace" : "Add", kind: s.isSet || s.optional || s.live ? undefined : "main", action: "edit", data: { secret: s.id } })}</span></div>`;
}
