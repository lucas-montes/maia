import { el } from "./dom";
import { refreshIcons } from "./icons";

/* Toasts and modals live outside the view outlet so they survive route
   changes; both use DaisyUI components. */

function ensureToastStack(): HTMLElement {
  let stack = document.getElementById("toast-stack");
  if (!stack) {
    stack = el(`<div class="toast toast-end toast-bottom z-[60]" id="toast-stack" aria-live="polite"></div>`);
    document.body.appendChild(stack);
  }
  return stack;
}

export function toast(message: string, kind: "ok" | "err" | "info" = "info"): void {
  const stack = ensureToastStack();
  const alertClass =
    kind === "ok" ? "alert-success" : kind === "err" ? "alert-error" : "alert-info";
  const node = el(`<div class="alert ${alertClass} py-2 text-sm shadow-lg"><span></span></div>`);
  (node.firstElementChild as HTMLElement).textContent = message;
  stack.appendChild(node);
  window.setTimeout(() => node.remove(), 4000);
}

export function confirmDialog(
  title: string,
  body: string,
  confirmLabel = "Delete",
  kind: "btn-error" | "btn-primary" = "btn-error",
): Promise<boolean> {
  return openDialog(title, body, [], confirmLabel, kind).then((ticked) => ticked !== null);
}

export interface Choice {
  id: string;
  label: string;
  checked: boolean;
}

/** A confirmation with a checklist: the ids left ticked, or null on cancel. */
export function checklistDialog(
  title: string,
  body: string,
  choices: Choice[],
  confirmLabel = "Delete",
): Promise<string[] | null> {
  return openDialog(title, body, choices, confirmLabel, "btn-error");
}

function openDialog(
  title: string,
  body: string,
  choices: Choice[],
  confirmLabel: string,
  kind: string,
): Promise<string[] | null> {
  let root = document.getElementById("modal-root") as HTMLElement | null;
  if (!root) {
    root = el(`<div id="modal-root"></div>`);
    document.body.appendChild(root);
  }
  root.innerHTML = "";
  const before = document.activeElement as HTMLElement | null;
  const dialog = el(`
    <dialog class="modal modal-open">
      <div class="modal-box ${choices.length ? "max-w-lg" : "max-w-sm"}">
        <h3 class="text-base font-semibold text-ink-100"></h3>
        <p class="py-4 text-sm text-ink-400"></p>
        <div class="max-h-72 space-y-2 overflow-auto" data-x="choices"></div>
        <div class="modal-action">
          <button class="ui-button" data-x="cancel">Cancel</button>
          <button class="ui-button ${kind === "btn-error" ? "ui-button-danger" : "ui-button-main"}" data-x="confirm"></button>
        </div>
      </div>
      <form method="dialog" class="modal-backdrop"><button>close</button></form>
    </dialog>`);
  (dialog.querySelector("h3") as HTMLElement).textContent = title;
  (dialog.querySelector("p") as HTMLElement).textContent = body;
  (dialog.querySelector("[data-x='confirm']") as HTMLElement).textContent = confirmLabel;
  const list = dialog.querySelector("[data-x='choices']") as HTMLElement;
  const boxes = choices.map((choice) => {
    const row = el(
      `<label class="flex cursor-pointer items-start gap-2 text-sm text-ink-200"><input type="checkbox" class="checkbox checkbox-sm" /><span class="min-w-0 break-words"></span></label>`,
    );
    (row.lastElementChild as HTMLElement).textContent = choice.label;
    const box = row.querySelector("input") as HTMLInputElement;
    box.checked = choice.checked;
    list.appendChild(row);
    return { id: choice.id, box };
  });
  root.appendChild(dialog);

  return new Promise((resolve) => {
    const done = (v: string[] | null) => {
      dialog.remove();
      before?.focus();
      document.removeEventListener("keydown", onKey, true);
      resolve(v);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        done(null);
      }
    };
    document.addEventListener("keydown", onKey, true);
    dialog.querySelector("[data-x='cancel']")?.addEventListener("click", () => done(null));
    dialog
      .querySelector("[data-x='confirm']")
      ?.addEventListener("click", () => done(boxes.filter((b) => b.box.checked).map((b) => b.id)));
    dialog.querySelector(".modal-backdrop")?.addEventListener("click", () => done(null));
    (dialog.querySelector("[data-x='cancel']") as HTMLElement)?.focus();
  });
}

/** Generic error surface for actions that have no inline status row. */
export function reportError(context: string, e: unknown): void {
  toast(`${context}: ${e}`, "err");
}

export function initOverlays(): void {
  ensureToastStack();
  if (!document.getElementById("modal-root")) {
    document.body.appendChild(el(`<div id="modal-root"></div>`));
  }
  refreshIcons();
}
