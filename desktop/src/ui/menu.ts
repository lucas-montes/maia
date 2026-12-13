import { escapeHtml } from "../lib/dom";

/* A short list that drops under the button that opened it, such as Read ▾
   with the reading strategies. Arrow keys move, Enter chooses, Escape or a
   click elsewhere closes it. Its looks are in styles/parts.css. */

export interface MenuItem {
  id: string;
  label: string;
  /** A second line: what it does, or why it cannot be chosen. */
  detail?: string;
  disabled?: boolean;
  /** Marked as the usual choice. */
  current?: boolean;
}

/** The menu's HTML, for a test or to draw it. */
export function menuHtml(items: MenuItem[], label: string): string {
  return `<div class="ui-menu" role="menu" aria-label="${escapeHtml(label)}">${items
    .map(
      (i) =>
        `<button type="button" role="menuitem" data-menu="${escapeHtml(i.id)}"${i.disabled ? " disabled" : ""}${i.current ? ` aria-current="true"` : ""}><span>${escapeHtml(i.label)}</span>${i.detail ? `<small>${escapeHtml(i.detail)}</small>` : ""}</button>`,
    )
    .join("")}</div>`;
}

/** Opens the menu under `anchor`; resolves with the chosen id, or null. */
export function openMenu(anchor: HTMLElement, items: MenuItem[], label: string): Promise<string | null> {
  return new Promise((resolve) => {
    const holder = document.createElement("div");
    holder.innerHTML = menuHtml(items, label);
    const menu = holder.firstElementChild as HTMLElement;
    document.body.append(menu);
    const at = anchor.getBoundingClientRect();
    const width = menu.offsetWidth;
    const left = Math.max(8, Math.min(at.left, window.innerWidth - width - 8));
    const below = at.bottom + 4 + menu.offsetHeight <= window.innerHeight;
    menu.style.left = `${left}px`;
    menu.style.top = below ? `${at.bottom + 4}px` : `${Math.max(8, at.top - 4 - menu.offsetHeight)}px`;
    anchor.setAttribute("aria-expanded", "true");

    const enabled = (): HTMLButtonElement[] => [...menu.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    const done = (value: string | null): void => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", keys, true);
      window.removeEventListener("resize", close);
      menu.remove();
      anchor.setAttribute("aria-expanded", "false");
      if (value === null) anchor.focus();
      resolve(value);
    };
    const close = (): void => done(null);
    const outside = (event: PointerEvent): void => {
      if (!menu.contains(event.target as Node)) close();
    };
    const keys = (event: KeyboardEvent): void => {
      const list = enabled();
      const now = list.indexOf(document.activeElement as HTMLButtonElement);
      if (event.key === "Escape" || event.key === "Tab") {
        event.preventDefault();
        event.stopPropagation();
        close();
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : -1;
        list[(now + step + list.length) % list.length]?.focus();
      }
    };
    menu.addEventListener("click", (event) => {
      const pick = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-menu]");
      if (pick && !pick.disabled) done(pick.dataset.menu!);
    });
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", keys, true);
    window.addEventListener("resize", close);
    (menu.querySelector<HTMLButtonElement>("button[aria-current]:not(:disabled)") ?? enabled()[0])?.focus();
  });
}
