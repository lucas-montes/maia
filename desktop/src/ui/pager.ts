import { escapeHtml } from "../lib/dom";
import { pageNumbers } from "./listState";

/* The pages of a long table: under it, where the rows shown are, Previous, the
   page numbers, Next, a box to go to any page and how many rows a page shows;
   beside the count above it, Previous and Next again. Pages count from 0 in
   code and from 1 on screen. */

/** A page number box once there are more pages than numbers shown. */
const JUMP_FROM = 8;

/** Previous or Next; `words` names it when `label` is only an arrow. */
const step = (label: string, words: string, to: number, disabled: boolean, which: "prev" | "next"): string =>
  `<button type="button" class="ui-button" data-action="page" data-page="${to}" data-step="${which}"${words ? ` aria-label="${escapeHtml(words)}"` : ""}${disabled ? " disabled" : ""}>${escapeHtml(label)}</button>`;

/** The pager under a table. Empty when everything fits on the smallest page. */
export function pagerHtml(page: number, pages: number, total: number, size: number, sizes: number[] = []): string {
  const choose = sizes.length > 0 && total > Math.min(...sizes);
  if (pages <= 1 && !choose) return "";
  const from = total ? page * size + 1 : 0;
  const to = Math.min(total, (page + 1) * size);
  const numbers = pageNumbers(page, pages)
    .map((n) =>
      n === null
        ? `<span class="ui-pager-gap" aria-hidden="true">…</span>`
        : `<button type="button" class="ui-page-number" data-action="page" data-page="${n}"${n === page ? ` aria-current="page"` : ""} aria-label="Page ${n + 1}">${n + 1}</button>`,
    )
    .join("");
  const where = `<span class="ui-pager-where">${from.toLocaleString()}–${to.toLocaleString()} of ${total.toLocaleString()}<small>Page ${page + 1} of ${pages}</small></span>`;
  const jump =
    pages >= JUMP_FROM
      ? `<label class="ui-pager-jump">Go to page<input class="ui-field" type="text" inputmode="numeric" autocomplete="off" data-page-jump value="${page + 1}" aria-label="Go to page, 1 to ${pages}" /></label>`
      : "";
  const turns = pages > 1 ? `<div class="ui-pager-turns">${step("Previous", "", page - 1, page === 0, "prev")}${numbers}${step("Next", "", page + 1, page >= pages - 1, "next")}</div>` : "";
  const picker = choose
    ? `<label class="ui-pager-size">Rows per page<select class="ui-field" data-page-size>${sizes.map((n) => `<option value="${n}"${n === size ? " selected" : ""}>${n}</option>`).join("")}</select></label>`
    : "";
  return `<nav class="ui-pager" aria-label="Pages">${where}${turns}<div class="ui-pager-more">${jump}${picker}</div></nav>`;
}

/** Previous and Next beside the count above a table, with the page it is on. */
export function pagerTopHtml(page: number, pages: number): string {
  if (pages <= 1) return "";
  return `<nav class="ui-pager-top" aria-label="Pages, above the table">${step("‹", "Previous page", page - 1, page === 0, "prev")}<span>Page ${page + 1} of ${escapeHtml(pages.toLocaleString())}</span>${step("›", "Next page", page + 1, page >= pages - 1, "next")}</nav>`;
}

/** Which control had the focus, to give it back after the pager is drawn again. */
function focusKey(e: Element | null): string | null {
  if (!(e instanceof HTMLElement)) return null;
  const nav = e.closest(".ui-pager, .ui-pager-top");
  if (!nav) return null;
  const where = nav.classList.contains("ui-pager-top") ? ".ui-pager-top" : ".ui-pager";
  if (e.dataset.pageJump !== undefined) return `${where} [data-page-jump]`;
  if (e.dataset.pageSize !== undefined) return `${where} [data-page-size]`;
  if (e.dataset.step) return `${where} [data-step='${e.dataset.step}']`;
  return `${where} [aria-current='page']`;
}

/** Gives the focus back to the same control of a pager that was drawn again, or
 *  to the page shown when that one is now disabled. */
export function refocus(root: ParentNode, key: string | null): void {
  if (!key) return;
  const again = root.querySelector<HTMLElement>(key);
  if (again && !(again as HTMLButtonElement).disabled) again.focus({ preventScroll: true });
  else root.querySelector<HTMLElement>(`${key.split(" ")[0]} [aria-current='page'], ${key.split(" ")[0]} [data-step]:not([disabled])`)?.focus({ preventScroll: true });
}

export interface PagerHandlers {
  /** Shows page `page`; `below` when it was asked for under the table. */
  turn: (page: number, below: boolean) => void;
  /** How many rows a page shows from now on. */
  resize?: (size: number) => void;
  /** How many pages there are now, for the page box. */
  pages: () => number;
}

/** Makes the pagers inside `root` work: their buttons, the page box (Enter or
 *  leaving it), the size select, and the left and right arrow keys on any of
 *  their buttons. The page is drawn again by `turn`; the focus stays put. */
export function wirePager(root: HTMLElement, h: PagerHandlers): () => void {
  const go = (page: number, from: Element | null): void => {
    const key = focusKey(from);
    const below = Boolean(from?.closest(".ui-pager"));
    h.turn(Math.max(0, Math.min(h.pages() - 1, page)), below);
    refocus(root, key);
  };
  const jump = (input: HTMLInputElement): void => {
    const n = Number.parseInt(input.value, 10);
    if (Number.isFinite(n)) go(n - 1, input);
  };
  const onClick = (event: Event): void => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>(".ui-pager [data-action='page'], .ui-pager-top [data-action='page']");
    if (!button || button.disabled) return;
    event.stopPropagation();
    go(Number(button.dataset.page), button);
  };
  const onChange = (event: Event): void => {
    const target = event.target as HTMLElement;
    if (target.matches(".ui-pager [data-page-size]") && h.resize) {
      event.stopPropagation();
      const key = focusKey(target);
      h.resize(Number((target as HTMLSelectElement).value));
      refocus(root, key);
    } else if (target.matches("[data-page-jump]")) {
      event.stopPropagation();
      jump(target as HTMLInputElement);
    }
  };
  const onKey = (event: KeyboardEvent): void => {
    const target = event.target as HTMLElement;
    if (target.matches("[data-page-jump]") && event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      jump(target as HTMLInputElement);
      return;
    }
    if ((event.key !== "ArrowLeft" && event.key !== "ArrowRight") || !target.matches(".ui-pager button, .ui-pager-top button")) return;
    const nav = target.closest(".ui-pager, .ui-pager-top")!;
    const turn = nav.querySelector<HTMLButtonElement>(`[data-step='${event.key === "ArrowLeft" ? "prev" : "next"}']`);
    if (!turn || turn.disabled) return;
    event.preventDefault();
    go(Number(turn.dataset.page), target);
  };
  root.addEventListener("click", onClick, true);
  root.addEventListener("change", onChange, true);
  root.addEventListener("keydown", onKey, true);
  return () => {
    root.removeEventListener("click", onClick, true);
    root.removeEventListener("change", onChange, true);
    root.removeEventListener("keydown", onKey, true);
  };
}
