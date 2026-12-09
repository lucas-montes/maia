import { escapeHtml } from "../lib/dom";

/* The pieces every page is made of, as HTML. Their looks are in
   styles/parts.css; the rules they follow are "The standard" in
   server/context/plans/desktop-ui-redesign.md. */

export interface ButtonSpec {
  label: string;
  /** main: the one main action; danger: removes something; else normal. */
  kind?: "main" | "danger";
  action?: string;
  submit?: boolean;
  disabled?: boolean;
  /** Extra data attributes, such as the row a button belongs to. */
  data?: Record<string, string>;
}

export function button({ label, kind, action, submit, disabled, data = {} }: ButtonSpec): string {
  const attributes = Object.entries({ ...(action ? { action } : {}), ...data })
    .map(([name, value]) => ` data-${name}="${escapeHtml(value)}"`)
    .join("");
  return `<button type="${submit ? "submit" : "button"}" class="ui-button${kind ? ` ui-button-${kind}` : ""}"${attributes}${disabled ? " disabled" : ""}>${escapeHtml(label)}</button>`;
}

/** done: nothing left; waiting: needs the user; failed; busy: in progress. */
export type State = "done" | "waiting" | "failed" | "busy";

export function stateLabel(state: State, words: string): string {
  return `<span class="ui-state ui-state-${state}">${escapeHtml(words)}</span>`;
}

/** What stands where the main button would, on pages the phone manages. */
export const phoneNote = `<span class="ui-note">Edit on the phone</span>`;

export function emptyList(title: string, how: string): string {
  return `<div class="ui-empty"><strong>${escapeHtml(title)}</strong><span>${escapeHtml(how)}</span></div>`;
}

/** Something to know before going on; `html` is HTML. */
export function notice(html: string): string {
  return `<div class="ui-notice">${html}</div>`;
}

/** A page that leads to others: a name, what is set there, and a link. */
export function linkList(rows: { href: string; title: string; summary: string }[]): string {
  return `<div class="ui-links">${rows.map((r) => `<a href="${escapeHtml(r.href)}"><strong>${escapeHtml(r.title)}</strong><span>${escapeHtml(r.summary)}</span></a>`).join("")}</div>`;
}

/** The way back to a list, and where this is. */
export function path(list: string, href: string, title: string): string {
  return `<h1 class="ui-path"><a href="${escapeHtml(href)}">${escapeHtml(list)}</a><span aria-hidden="true">/</span><span>${escapeHtml(title)}</span></h1>`;
}

/** Something went wrong, said where it happened. */
export function problem(message: string): string {
  return message ? `<div class="ui-problem" role="alert">${escapeHtml(message)}</div>` : "";
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** A titled group on an item page; `body` is HTML. */
export function section(title: string, body: string, action = ""): string {
  return `<section class="ui-section"><header><h2>${escapeHtml(title)}</h2>${action}</header>${body}</section>`;
}

/** Labelled values, one per line. Values left empty are not shown. */
export function facts(rows: [label: string, value: string | number | null | undefined][]): string {
  const shown = rows.filter(([, value]) => value !== null && value !== undefined && value !== "");
  return `<dl class="ui-facts">${shown.map(([label, value]) => `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(String(value))}</dd>`).join("")}</dl>`;
}
