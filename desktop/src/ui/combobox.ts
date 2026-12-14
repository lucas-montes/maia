import { escapeHtml } from "../lib/dom";

/* A field that finds one thing as you type: the results drop under it, ↑ ↓
   move, Enter or a click chooses, Escape closes. The last row can be an
   action, such as creating what was typed. Its looks are in styles/parts.css. */

export interface ComboItem {
  id: string;
  title: string;
  detail?: string;
  /** An action rather than a thing, drawn apart at the end (Create …). */
  action?: boolean;
}

/** The field's HTML; `key` names it for {@link attachCombobox}. */
export function comboboxHtml(key: string, label: string, placeholder: string): string {
  return `<span class="ui-combo"><input class="ui-combo-field" type="text" data-combo="${escapeHtml(key)}" role="combobox" aria-expanded="false" aria-autocomplete="list" aria-label="${escapeHtml(label)}" placeholder="${escapeHtml(placeholder)}" autocomplete="off" /></span>`;
}

/** The results' HTML, the `active` one marked. */
export function comboListHtml(items: ComboItem[], active: number, label: string): string {
  return `<div class="ui-combo-list" role="listbox" aria-label="${escapeHtml(label)}">${items
    .map(
      (i, n) =>
        `${i.action && n > 0 ? `<hr />` : ""}<div role="option" data-option="${n}" class="${i.action ? "is-action" : ""}" aria-selected="${n === active}"><span>${escapeHtml(i.title)}</span>${i.detail ? `<small>${escapeHtml(i.detail)}</small>` : ""}</div>`,
    )
    .join("")}</div>`;
}

/** The row ↑ or ↓ moves to, wrapping round. */
export function moveActive(active: number, step: 1 | -1, count: number): number {
  return count ? (active + step + count) % count : -1;
}

/** Makes the field found under `root` by `key` work; returns its undo. */
export function attachCombobox(
  root: HTMLElement,
  key: string,
  options: { label: string; items: (query: string) => ComboItem[]; pick: (item: ComboItem, query: string) => void },
): () => void {
  const input = root.querySelector<HTMLInputElement>(`input[data-combo="${CSS.escape(key)}"]`);
  if (!input) return () => {};
  const holder = input.parentElement as HTMLElement;
  let items: ComboItem[] = [];
  let active = 0;
  const close = (): void => {
    holder.querySelector(".ui-combo-list")?.remove();
    input.setAttribute("aria-expanded", "false");
  };
  const paint = (): void => {
    items = options.items(input.value.trim());
    active = Math.min(active, items.length - 1);
    holder.querySelector(".ui-combo-list")?.remove();
    holder.insertAdjacentHTML("beforeend", comboListHtml(items, active, options.label));
    input.setAttribute("aria-expanded", "true");
  };
  const choose = (n: number): void => {
    const item = items[n];
    if (!item) return;
    const query = input.value.trim();
    close();
    options.pick(item, query);
  };
  const onInput = (): void => {
    active = 0;
    paint();
  };
  const onKey = (event: KeyboardEvent): void => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!holder.querySelector(".ui-combo-list")) paint();
      else {
        active = moveActive(active, event.key === "ArrowDown" ? 1 : -1, items.length);
        paint();
      }
    } else if (event.key === "Enter") {
      // The page's own Enter (save a line) is not this one.
      event.preventDefault();
      event.stopPropagation();
      choose(active);
    } else if (event.key === "Escape" && holder.querySelector(".ui-combo-list")) {
      event.stopPropagation();
      close();
    }
  };
  // Pressed, not clicked: a click comes after the field has lost its focus.
  const onPress = (event: MouseEvent): void => {
    const option = (event.target as HTMLElement).closest<HTMLElement>("[data-option]");
    if (!option) return;
    event.preventDefault();
    choose(Number(option.dataset.option));
  };
  input.addEventListener("focus", paint);
  input.addEventListener("input", onInput);
  input.addEventListener("keydown", onKey);
  input.addEventListener("blur", close);
  holder.addEventListener("mousedown", onPress);
  return () => {
    input.removeEventListener("focus", paint);
    input.removeEventListener("input", onInput);
    input.removeEventListener("keydown", onKey);
    input.removeEventListener("blur", close);
    holder.removeEventListener("mousedown", onPress);
  };
}
