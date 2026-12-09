import { formatAddress, parseAddress, type Address } from "./lib/address";
import { hasUnsaved, mayLeave } from "./lib/leave";
import { routeAtom, type ViewId } from "./lib/stores";

export interface ViewModule {
  /** Build the view inside `root`, an element of its own; return a dispose
   *  function. `item` is the one the address names, if any. */
  mount(root: HTMLElement, item: string | null): () => void;
  /** For views that keep their open item in a store: called before `mount` when
   *  the address names an item, and with null when it goes back to the list. */
  show?(item: string | null): void;
}

/**
 * Hash router: swaps only the outlet's content on navigation. The shell
 * (sidebar/topbar) is mounted once and never re-created.
 *
 * Every visit gets a new element, so listeners a view adds to its `root` go
 * away with it.
 */
export function startRouter(outlet: HTMLElement, routes: Record<ViewId, ViewModule>): void {
  const views = Object.keys(routes);
  let dispose: (() => void) | null = null;
  let current: Address | null = null;
  /** Where each list was scrolled to when one of its items was opened. */
  const scrolledTo = new Map<ViewId, number>();

  let asking = false;

  const onAddress = async (): Promise<void> => {
    const next = parseAddress(window.location.hash, views) ?? { view: "dashboard", item: null };
    if (current && formatAddress(current) === formatAddress(next)) return;
    if (current && hasUnsaved()) {
      // Stay while asking, and go only on a yes.
      window.history.replaceState(null, "", formatAddress(current));
      if (asking) return;
      asking = true;
      const leave = await mayLeave();
      asking = false;
      if (leave) window.location.hash = formatAddress(next);
      return;
    }
    open(next);
  };

  const open = (next: Address): void => {
    const previous = current;
    if (previous && previous.item === null) scrolledTo.set(previous.view, outlet.scrollTop);
    current = next;

    routeAtom.set(next.view);
    dispose?.();
    const root = document.createElement("div");
    // No box of its own: what the view renders is laid out by the outlet.
    root.style.display = "contents";
    outlet.replaceChildren(root);
    outlet.scrollTop = 0;

    const backToList = previous?.view === next.view && previous.item !== null && next.item === null;
    const view = routes[next.view];
    if (next.item !== null || backToList) view.show?.(next.item);
    dispose = view.mount(root, next.item) ?? null;
    if (backToList) restoreScroll(outlet, root, scrolledTo.get(next.view) ?? 0);
  };

  window.addEventListener("hashchange", () => void onAddress());
  void onAddress();
}

/** Scrolls back to `top` as soon as the list is long enough, which can take a
 *  moment while it loads; gives up after a second, or when the user moves on. */
function restoreScroll(outlet: HTMLElement, root: HTMLElement, top: number): void {
  if (top === 0) return;
  const until = performance.now() + 1000;
  let userMoved = false;
  const moved = (): void => {
    userMoved = true;
  };
  for (const type of ["wheel", "keydown", "pointerdown"]) outlet.addEventListener(type, moved, { once: true, passive: true });
  const attempt = (): void => {
    if (userMoved || !root.isConnected) return;
    outlet.scrollTop = top;
    if (Math.abs(outlet.scrollTop - top) > 1 && performance.now() < until) requestAnimationFrame(attempt);
  };
  attempt();
}
