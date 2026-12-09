import type { ViewId } from "./stores";

/** Where the app is: a page, and the item open on it. In the window's address
 *  as `#/ingredients` or `#/ingredients/<id>`. */
export interface Address {
  view: ViewId;
  item: string | null;
}

/** The item of a form for something that does not exist yet. */
export const NEW_ITEM = "new";

export function formatAddress({ view, item }: Address): string {
  return item === null ? `#/${view}` : `#/${view}/${encodeURIComponent(item)}`;
}

/** Reads an address; null when it names no known page. */
export function parseAddress(hash: string, views: readonly string[]): Address | null {
  const [, view, item] = /^#\/?([^/]*)(?:\/(.*))?$/.exec(hash) ?? [];
  if (!view || !views.includes(view)) return null;
  try {
    return { view: view as ViewId, item: item ? decodeURIComponent(item) : null };
  } catch {
    return { view: view as ViewId, item: null };
  }
}

/** Opens a page, or one item on it. */
export function goTo(view: ViewId, item: string | null = null): void {
  window.location.hash = formatAddress({ view, item });
}
