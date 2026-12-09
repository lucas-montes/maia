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
  /** Paginated lists: how many rows a page shows, as the user chose. */
  size: number;
}

export const PAGE = 200;

/** How many rows a paginated list shows at once, until the user picks another
 *  of `PAGE_SIZES`. */
export const PAGE_SIZE = 20;
export const PAGE_SIZES = [10, 20, 50];

const states = new Map<string, ListState<unknown>>();

export function listState<T>(view: string): ListState<T> {
  let state = states.get(view);
  if (!state) {
    state = { rows: null, search: "", filters: {}, drawn: PAGE, order: [], page: 0, size: savedSize(view) };
    states.set(view, state);
  }
  return state as ListState<T>;
}


/** The page to show, kept inside the pages there are, and its rows. */
export function pageOf<T>(rows: T[], page: number, size = PAGE_SIZE): { page: number; pages: number; shown: T[] } {
  const pages = Math.max(1, Math.ceil(rows.length / size));
  const at = Math.min(Math.max(0, page), pages - 1);
  return { page: at, pages, shown: rows.slice(at * size, (at + 1) * size) };
}

const sizeKey = (view: string): string => `maia.pageSize.${view}`;

/** The rows per page the user chose for this list, kept between visits. */
function savedSize(view: string): number {
  try {
    const n = Number(localStorage.getItem(sizeKey(view)));
    return PAGE_SIZES.includes(n) ? n : PAGE_SIZE;
  } catch {
    return PAGE_SIZE;
  }
}

/** Shows `size` rows a page from the first page on, now and next time. */
export function setPageSize(view: string, size: number): void {
  const state = listState(view);
  state.size = size;
  state.page = 0;
  try {
    localStorage.setItem(sizeKey(view), String(size));
  } catch {
    // Not kept: the choice still holds until the app closes.
  }
}

/** The page numbers to offer, from 0: both ends and two on each side of the
 *  current one, with null for each gap. A gap of one page is that page. */
export function pageNumbers(page: number, pages: number): (number | null)[] {
  const shown = Array.from({ length: pages }, (_, i) => i).filter((n) => n === 0 || n === pages - 1 || Math.abs(n - page) <= 2);
  return shown.flatMap((n, i) => {
    const skipped = i === 0 ? 0 : n - shown[i - 1] - 1;
    return skipped === 0 ? [n] : skipped === 1 ? [n - 1, n] : [null, n];
  });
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
