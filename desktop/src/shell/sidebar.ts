import { formatAddress } from "../lib/address";
import { el, escapeHtml } from "../lib/dom";
import { refreshIcons } from "../lib/icons";
import { countsAtom, routeAtom, syncAtom, type ViewId } from "../lib/stores";
import { NAV, NAV_BOTTOM, type NavPage } from "./nav";

function link({ view, label, icon }: NavPage): string {
  return `<a class="app-nav-link" href="${formatAddress({ view, item: null })}" data-view="${view}">
    <i data-lucide="${icon}"></i><span>${escapeHtml(label)}</span><span data-slot="side"></span>
  </a>`;
}

/** Every page in its group, always open. Built once; after that only the
 *  current page, the counts and the server's status change. */
export function mountSidebar(container: HTMLElement): () => void {
  const groups = import.meta.env.DEV
    ? [...NAV, { name: "Development", pages: [{ view: "parts" as ViewId, label: "Parts", icon: "beaker" }] }]
    : NAV;
  const sidebar = el(`
    <nav class="app-sidebar" aria-label="Pages">
      <div class="app-nav">
        ${groups
          .map(
            (g, i) =>
              `<div${g.name ? ` role="group" aria-labelledby="nav-${i}"><h2 id="nav-${i}">${escapeHtml(g.name)}</h2>` : ">"}${g.pages.map(link).join("")}</div>`,
          )
          .join("")}
      </div>
      <div class="app-nav app-nav-bottom"><div>${NAV_BOTTOM.map(link).join("")}</div></div>
    </nav>`);
  container.replaceChildren(sidebar);
  refreshIcons(sidebar);

  const side = (view: ViewId, text: string, state: string, title = ""): void => {
    const slot = sidebar.querySelector<HTMLElement>(`[data-view='${view}'] [data-slot='side']`)!;
    slot.textContent = text;
    slot.className = state;
    slot.title = title;
  };

  const unsubs = [
    routeAtom.subscribe((route) => {
      sidebar.querySelectorAll<HTMLElement>("[data-view]").forEach((a) => {
        if (a.dataset.view !== route) return a.removeAttribute("aria-current");
        a.setAttribute("aria-current", "page");
        a.scrollIntoView({ block: "nearest" });
      });
    }),
    countsAtom.subscribe((counts) => {
      const w = counts?.waiting;
      const receipts = w ? w.receiptsToCheck + w.receiptsFailed : 0;
      side("receipts", receipts ? String(receipts) : "", "ui-state-waiting", receipts ? `${w!.receiptsToCheck} to check, ${w!.receiptsFailed} not read` : "");
      side("statements", w?.statements ? String(w.statements) : "", "ui-state-waiting", w?.statements ? `${w.statements} to import` : "");
    }),
    syncAtom.subscribe(({ info }) => {
      if (!info) return;
      if (info.isListening) side("sync", "Online", "ui-state-done", "The server is running");
      else side("sync", "Offline", "ui-state-failed", "The server does not answer, so nothing can be saved");
    }),
  ];
  return () => unsubs.forEach((unsub) => unsub());
}
