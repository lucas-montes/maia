import { el, escapeHtml } from "../lib/dom";
import { fieldsHtml, rawValues, readValues, showErrors, type Field, type Values } from "./form";
import { button, errorText } from "./parts";

/* The two pop-ups the standard allows besides confirming a delete: choosing one of
   many, and a few fields for something that is needed right now. */

export interface PickRow {
  id: string;
  title: string;
  detail: string;
  /** On the right: an amount, a place. */
  side?: string;
  current?: boolean;
}

function open(html: string, label: string): { dialog: HTMLElement; close: () => void; onCancel: (f: () => void) => void } {
  const before = document.activeElement as HTMLElement | null;
  const dialog = el(`<dialog class="modal modal-open" aria-label="${escapeHtml(label)}"><div class="modal-box rv-pop">${html}</div></dialog>`);
  let cancelled = (): void => {};
  const onKey = (e: KeyboardEvent): void => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    cancelled();
  };
  document.addEventListener("keydown", onKey, true);
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog || (event.target as HTMLElement).closest("[data-action='cancel']")) cancelled();
  });
  document.body.append(dialog);
  return {
    dialog,
    close: () => {
      document.removeEventListener("keydown", onKey, true);
      dialog.remove();
      before?.focus();
    },
    onCancel: (f) => {
      cancelled = f;
    },
  };
}

/** Lets the user search and choose one; null when they close it. `extra` is HTML
 *  under the search, such as a field that goes with the choice. */
export function pickOne<T = string>(
  title: string,
  hint: string,
  rows: (search: string) => PickRow[],
  empty: string,
  extra?: { html: string; read: (dialog: HTMLElement) => T },
): Promise<{ id: string; extra: T | undefined } | null> {
  return new Promise((resolve) => {
    const { dialog, close, onCancel } = open(
      `<header><div><h2>${escapeHtml(title)}</h2><p>${escapeHtml(hint)}</p></div>${button({ label: "Cancel", action: "cancel" })}</header>
      <input class="ui-field" type="search" placeholder="Search" aria-label="Search" />
      ${extra?.html ?? ""}
      <div class="rv-picks"></div>`,
      title,
    );
    const search = dialog.querySelector("input[type='search']") as HTMLInputElement;
    const list = dialog.querySelector(".rv-picks") as HTMLElement;
    const paint = (): void => {
      const found = rows(search.value.trim());
      list.innerHTML = found.length
        ? found
            .map((r) => `<button type="button" data-pick="${escapeHtml(r.id)}"${r.current ? ` aria-current="true"` : ""}><span>${escapeHtml(r.title)}<small>${escapeHtml(r.detail)}</small></span>${r.side ? `<span>${escapeHtml(r.side)}</span>` : ""}</button>`)
            .join("")
        : `<p>${escapeHtml(empty)}</p>`;
    };
    const done = (value: { id: string; extra: T | undefined } | null): void => {
      close();
      resolve(value);
    };
    onCancel(() => done(null));
    search.addEventListener("input", paint);
    dialog.addEventListener("keydown", (event) => {
      const picks = [...list.querySelectorAll<HTMLElement>("[data-pick]")];
      const at = picks.indexOf(document.activeElement as HTMLElement);
      if (event.key === "Enter" && event.target === search && picks[0]) {
        event.preventDefault();
        picks[0].click();
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        (picks[at + (event.key === "ArrowDown" ? 1 : -1)] ?? search).focus();
      }
    });
    list.addEventListener("click", (event) => {
      const id = (event.target as HTMLElement).closest<HTMLElement>("[data-pick]")?.dataset.pick;
      if (id) done({ id, extra: extra?.read(dialog) });
    });
    paint();
    search.focus();
  });
}

/** A small form; resolves once `save` took the values, or with false when closed. */
export function askFields(title: string, hint: string, fields: Field[], label: string, save: (values: Values) => Promise<unknown>): Promise<boolean> {
  return new Promise((resolve) => {
    const { dialog, close, onCancel } = open(
      `<form novalidate><header><div><h2>${escapeHtml(title)}</h2><p>${escapeHtml(hint)}</p></div></header>
      <div class="ui-form">${fieldsHtml(fields)}</div><p class="ui-error" data-slot="failed"></p>
      <div class="ui-actions">${button({ label: "Cancel", action: "cancel" })}${button({ label, kind: "main", submit: true })}</div></form>`,
      title,
    );
    const form = dialog.querySelector("form") as HTMLFormElement;
    const submit = form.querySelector("[type='submit']") as HTMLButtonElement;
    const done = (saved: boolean): void => {
      close();
      resolve(saved);
    };
    onCancel(() => {
      if (!submit.disabled) done(false);
    });
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (submit.disabled) return;
      const result = readValues(fields, rawValues(form));
      showErrors(form, "errors" in result ? result.errors : {});
      if ("errors" in result) return;
      submit.disabled = true;
      try {
        await save(result.values);
        done(true);
      } catch (e) {
        submit.disabled = false;
        form.querySelector("[data-slot='failed']")!.textContent = errorText(e);
      }
    });
    const first = form.querySelector<HTMLInputElement>(".ui-field");
    first?.focus();
    first?.select?.();
  });
}
