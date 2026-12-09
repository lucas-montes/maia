/** What a list remembers while one of its items is open: its rows, so it is
 *  there at once on the way back, and what the user was looking at. */
export interface ListState<T> {
  rows: T[] | null;
  search: string;
  filters: Record<string, string>;
  /** How many rows are drawn; more are added while scrolling. */
  drawn: number;
  /** The ids of every matching row, in order, for Previous and Next. */
  order: string[];
  /** Paginated lists: the page shown, from 0. */
  page: number;
}

export const PAGE = 200;

const states = new Map<string, ListState<unknown>>();

export function listState<T>(view: string): ListState<T> {
  let state = states.get(view);
  if (!state) {
    state = { rows: null, search: "", filters: {}, drawn: PAGE, order: [], page: 0 };
    states.set(view, state);
  }
  return state as ListState<T>;
}

/** How many rows a paginated list shows at once. */
export const PAGE_SIZE = 20;

/** The page to show, kept inside the pages there are, and its rows. */
export function pageOf<T>(rows: T[], page: number, size = PAGE_SIZE): { page: number; pages: number; shown: T[] } {
  const pages = Math.max(1, Math.ceil(rows.length / size));
  const at = Math.min(Math.max(0, page), pages - 1);
  return { page: at, pages, shown: rows.slice(at * size, (at + 1) * size) };
}

/** The items before and after `id` in the list it was opened from. */
export function neighbours(order: string[], id: string): { previous: string | null; next: string | null } {
  const i = order.indexOf(id);
  return { previous: i > 0 ? order[i - 1] : null, next: i >= 0 && i < order.length - 1 ? order[i + 1] : null };
}

/** Every word of `search` somewhere in `text`, whatever the case or accents. */
export function matches(text: string, search: string): boolean {
  const plain = (s: string): string => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const haystack = plain(text);
  return plain(search).split(/\s+/).every((word) => haystack.includes(word));
}
