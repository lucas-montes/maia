import { formatAddress, goTo, NEW_ITEM } from "../lib/address";
import { el, escapeHtml } from "../lib/dom";
import { guardForm, mayLeave } from "../lib/leave";
import { confirmDialog } from "../lib/overlay";
import type { ViewId } from "../lib/stores";
import { fieldsHtml, rawValues, readValues, showErrors, type Field, type Values } from "./form";
import { listState, neighbours } from "./listState";
import { mountHistorySection } from "./history";
import { button, emptyList, errorText, path, phoneNote, problem } from "./parts";

export interface ItemPage<T> {
  view: ViewId;
  /** The list's title, which is the way back to it. */
  list: string;
  /** "ingredient" */
  noun: string;
  /** Null when there is no such item. */
  load: (id: string) => Promise<T | null>;
  title: (item: T) => string;
  /** The item, as HTML: sections of facts, tables and charts. */
  details: (item: T) => string;
  /** Called with the details on screen, for charts and the like; `reload`
   *  reads the item again, as after a change made from its details. */
  onDetails?: (element: HTMLElement, item: T, reload: () => Promise<void>) => void | (() => void);
  /** The item in the history (its table and id): a History section under
   *  the details, newest first, with Undo. */
  history?: (item: T) => { table: string; id: string };
  /** HTML between the heading and the details. */
  above?: () => string;
  /** Buttons of the page's own, before Edit; `run` gets the item and a way to
   *  read it again. */
  actions?: { label: string; action: string; run: (item: T, reload: () => Promise<void>) => void | Promise<void> }[];
  /** Why there is no form, when it is not that the phone manages it. */
  note?: string;
  /** Null when the item cannot be changed here. */
  form: null | {
    /** The same fields for a new item (null) and an existing one. */
    fields: (item: T | null) => Field[];
    /** Saves and returns the item's id. */
    save: (values: Values, item: T | null) => Promise<string>;
    /** Called with the form on screen, for the buttons beside its fields. */
    onForm?: (element: HTMLElement, item: T | null) => void;
    remove?: { label: string; when?: (item: T) => boolean; consequence: (item: T) => string; run: (item: T) => Promise<unknown> };
  };
}

/** The standard page of one large item: its details, which Edit turns into the
 *  form. The address `new` opens the form empty. */
export function mountItemPage<T>(root: HTMLElement, id: string, page: ItemPage<T>): () => void {
  const creating = id === NEW_ITEM;
  let item: T | null = null;
  let closed = false;
  let disposeDetails: (() => void) | void;
  let release: (() => void) | null = null;

  const view = el(`<div class="ui-page ui-item"></div>`);
  root.replaceChildren(view);

  const heading = (title: string): string => path(page.list, formatAddress({ view: page.view, item: null }), title);

  const leaveForm = (): void => {
    release?.();
    release = null;
  };

  const showDetails = (failure = ""): void => {
    disposeDetails?.();
    disposeDetails = undefined;
    leaveForm();
    if (!item) {
      view.innerHTML = `<header class="ui-head">${heading(failure ? "Not loaded" : "Not found")}</header>${failure ? problem(failure) : emptyList(`This ${page.noun} no longer exists`, "It may have been deleted on another device.")}`;
      return;
    }
    const { previous, next } = neighbours(listState(page.view).order, id);
    const step = (label: string, to: string | null): string => button({ label, action: "step", disabled: to === null, data: { to: to ?? "" } });
    view.innerHTML = `
      <header class="ui-head">
        ${heading(page.title(item))}
        <div class="ui-actions">
          ${previous || next ? step("Previous", previous) + step("Next", next) : ""}
          ${(page.actions ?? []).map((a) => button({ label: a.label, action: a.action })).join("")}
          ${page.form ? button({ label: "Edit", kind: "main", action: "edit" }) : page.note ? `<span class="ui-note">${escapeHtml(page.note)}</span>` : phoneNote}
        </div>
      </header>
      ${problem(failure)}${page.above?.() ?? ""}
      <div class="ui-details">${page.details(item)}</div>`;
    const own = page.onDetails?.(view.querySelector(".ui-details") as HTMLElement, item, () => load());
    const subject = page.history?.(item);
    const history = subject
      ? mountHistorySection(view, subject, { href: formatAddress({ view: page.view, item: id }), label: page.title(item) }, () => void load())
      : undefined;
    disposeDetails = () => {
      own?.();
      history?.();
    };
  };

  const showForm = (): void => {
    if (!page.form) return;
    disposeDetails?.();
    disposeDetails = undefined;
    const fields = page.form.fields(item);
    const remove = item && (page.form.remove?.when?.(item) ?? true) ? page.form.remove : null;
    view.innerHTML = `
      <form novalidate>
        <header class="ui-head">
          ${heading(item ? page.title(item) : `New ${page.noun}`)}
          <div class="ui-actions">${button({ label: "Cancel", action: "cancel" })}${button({ label: "Save", kind: "main", submit: true })}</div>
        </header>
        <div data-slot="problem"></div>
        <div class="ui-form">${fieldsHtml(fields)}</div>
        ${remove && item ? `<footer class="ui-remove"><span>${escapeHtml(remove.consequence(item))}</span>${button({ label: remove.label, kind: "danger", action: "remove" })}</footer>` : ""}
      </form>`;
    const form = view.querySelector("form") as HTMLFormElement;
    // After onForm, so what it adds is part of the form as it was opened.
    page.form.onForm?.(form, item);
    const before = JSON.stringify(rawValues(form));
    leaveForm();
    release = guardForm(() => JSON.stringify(rawValues(form)) !== before);
    form.querySelector<HTMLElement>(".ui-field")?.focus();

    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const save = form.querySelector<HTMLButtonElement>("[type='submit']")!;
      if (save.disabled) return;
      const result = readValues(fields, rawValues(form));
      showErrors(form, "errors" in result ? result.errors : {});
      if ("errors" in result) return;
      save.disabled = true;
      try {
        const saved = await page.form!.save(result.values, item);
        if (closed) return;
        leaveForm();
        // In place of "new", so going back does not reopen an empty form.
        if (creating) window.location.replace(formatAddress({ view: page.view, item: saved }));
        else await load();
      } catch (e) {
        save.disabled = false;
        (form.querySelector("[data-slot='problem']") as HTMLElement).innerHTML = problem(`Not saved: ${errorText(e)}`);
      }
    });
  };

  const load = async (): Promise<void> => {
    try {
      item = await page.load(id);
      if (!closed) showDetails();
    } catch (e) {
      if (!closed) showDetails(`Could not load this ${page.noun}: ${errorText(e)}`);
    }
  };

  const cancel = async (ask: boolean): Promise<void> => {
    if (ask && !(await mayLeave())) return;
    leaveForm();
    if (creating) goTo(page.view);
    else showDetails();
  };

  const remove = async (): Promise<void> => {
    const r = page.form?.remove;
    if (!r || !item || !(await confirmDialog(r.label.includes(" ") ? `${r.label}?` : `${r.label} this ${page.noun}?`, r.consequence(item), r.label))) return;
    try {
      await r.run(item);
      if (closed) return;
      leaveForm();
      goTo(page.view);
    } catch (e) {
      (view.querySelector("[data-slot='problem']") as HTMLElement).innerHTML = problem(errorText(e));
    }
  };

  view.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-action]");
    if (target?.dataset.action === "edit") showForm();
    else if (target?.dataset.action === "cancel") void cancel(false);
    else if (target?.dataset.action === "remove") void remove();
    else if (target?.dataset.action === "step" && target.dataset.to) goTo(page.view, target.dataset.to);
    else {
      const own = page.actions?.find((a) => a.action === target?.dataset.action);
      if (own && item) void own.run(item, () => load());
    }
  });
  view.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !release) return;
    event.preventDefault();
    void cancel(true);
  });

  if (creating) showForm();
  else void load();
  return () => {
    closed = true;
    disposeDetails?.();
    leaveForm();
  };
}
