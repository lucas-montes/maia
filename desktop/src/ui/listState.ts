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
}

export const PAGE = 200;

const states = new Map<string, ListState<unknown>>();

export function listState<T>(view: string): ListState<T> {
  let state = states.get(view);
  if (!state) {
    state = { rows: null, search: "", filters: {}, drawn: PAGE, order: [] };
    states.set(view, state);
  }
  return state as ListState<T>;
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
