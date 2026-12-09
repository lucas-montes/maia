import { api } from "../lib/api";
import { countsAtom, routeAtom, syncAtom } from "../lib/stores";
import { mountSidebar } from "./sidebar";

const REFRESH_MS = 30_000;

/**
 * Build the app shell exactly once: the sidebar and the main area, with room
 * for a drawer after them. Only the outlet's content changes with the route.
 * Returns the outlet.
 */
export function mountShell(appRoot: HTMLElement): HTMLElement {
  appRoot.innerHTML = `
    <div class="app-body">
      <div class="min-h-0" data-slot="sidebar"></div>
      <main class="app-main">
        <div class="app-main-scroll" data-slot="outlet"></div>
      </main>
    </div>
  `;
  mountSidebar(appRoot.querySelector("[data-slot='sidebar']") as HTMLElement);

  // Work gets done on the pages themselves, so the counts are read again on
  // every move between them, and now and then for what arrives on its own.
  routeAtom.subscribe(refreshCounts);
  refreshStatus();
  window.setInterval(() => {
    refreshCounts();
    refreshStatus();
  }, REFRESH_MS);
  return appRoot.querySelector("[data-slot='outlet']") as HTMLElement;
}

function refreshCounts(): void {
  api
    .getCounts()
    .then((res) => {
      if (res.success && res.data) countsAtom.set(res.data);
    })
    .catch(() => {});
}

function refreshStatus(): void {
  api
    .syncInfo()
    .then((info) => syncAtom.set({ ...syncAtom.get(), info }))
    .catch(() => {});
}
