import { escapeHtml } from "../lib/dom";

/* Tables ordered by a column: its name is a button. Pressed again it goes up,
   then down, then back to the order the rows came in. The choice is kept as
   "<column>:asc" or "<column>:desc", "" for none. */

/** What a column orders by; null or undefined for a row with nothing to order by,
 *  which goes last either way. */
export type SortKey = number | string | null | undefined;

export function nextSort(now: string, column: string): string {
  if (now === `${column}:asc`) return `${column}:desc`;
  return now === `${column}:desc` ? "" : `${column}:asc`;
}

function parse(sort: string): { column: string; down: boolean } | null {
  const [column, way] = sort.split(":");
  return column ? { column, down: way === "desc" } : null;
}

const words = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

export function compareKeys(a: SortKey, b: SortKey): number {
  if (typeof a === "number" && typeof b === "number") return a - b;
  return words.compare(String(a), String(b));
}

/** The rows in the chosen order, or as they came when none is chosen. Rows that
 *  tie keep the order they came in. */
export function sortRows<T>(rows: T[], sort: string, key: (column: string) => ((row: T) => SortKey) | undefined): T[] {
  const chosen = parse(sort);
  const by = chosen && key(chosen.column);
  if (!chosen || !by) return rows;
  const keyed = rows.map((row) => ({ row, k: by(row) }));
  const blank = (k: SortKey): boolean => k === null || k === undefined || (typeof k === "number" && Number.isNaN(k)) || k === "";
  return keyed
    .sort((a, b) => {
      if (blank(a.k) || blank(b.k)) return Number(blank(a.k)) - Number(blank(b.k));
      return (chosen.down ? -1 : 1) * compareKeys(a.k, b.k);
    })
    .map((x) => x.row);
}

/** A column's name as the button that orders by it; `title` is HTML. */
export function sortButton(column: string, title: string): string {
  return `<button type="button" class="ui-sort" data-sort="${escapeHtml(column)}">${title}</button>`;
}

/** Marks the header ordered by on the table, `aria-sort` on its cell. */
export function showSort(scope: HTMLElement, sort: string): void {
  const chosen = parse(sort);
  scope.querySelectorAll<HTMLElement>("[data-sort]").forEach((b) => {
    const th = b.closest("th");
    if (!th) return;
    if (chosen && b.dataset.sort === chosen.column) th.setAttribute("aria-sort", chosen.down ? "descending" : "ascending");
    else th.removeAttribute("aria-sort");
  });
}

/** Wires every sort button under `scope`: `change` gets the new choice. */
export function wireSort(scope: HTMLElement, now: () => string, change: (sort: string) => void): void {
  scope.addEventListener("click", (event) => {
    const b = (event.target as HTMLElement).closest<HTMLElement>("[data-sort]");
    if (!b || !scope.contains(b)) return;
    event.stopPropagation();
    const sort = nextSort(now(), b.dataset.sort!);
    showSort(scope, sort);
    change(sort);
  });
  showSort(scope, now());
}

/* Tables drawn whole, without pages of their own, are ordered where they are:
   a table with `data-sorts="<name>"` and `sortButton` headers orders its rows by
   each cell's `data-v`, or by its words when it has none. The choice holds for
   every table of that name while the app runs. */

const tableSorts = new Map<string, string>();

function cellKey(cell: HTMLTableCellElement | undefined): SortKey {
  if (!cell) return null;
  const v = cell.dataset.v;
  if (v === undefined) return cell.textContent?.trim() || null;
  if (v === "") return null;
  return Number.isFinite(Number(v)) ? Number(v) : v;
}

/** Puts the rows of every such table under `scope` in its chosen order. A table
 *  with a row being edited is left as it is. */
export function sortTables(scope: HTMLElement): void {
  for (const table of scope.querySelectorAll<HTMLTableElement>("table[data-sorts]")) {
    const sort = tableSorts.get(table.dataset.sorts!) ?? "";
    if (table.tHead) showSort(table.tHead, sort);
    const body = table.tBodies[0];
    if (!body || body.querySelector(".ui-editing")) continue;
    const rows = [...body.rows];
    rows.forEach((row, i) => (row.dataset.at ??= String(i)));
    rows.sort((a, b) => Number(a.dataset.at) - Number(b.dataset.at));
    body.append(...sortRows(rows, sort, (column) => (row) => cellKey(row.cells[Number(column)])));
  }
}

/** Orders those tables when a header is pressed; returns the cleanup. */
export function wireTableSorts(scope: HTMLElement): () => void {
  const click = (event: Event): void => {
    const b = (event.target as HTMLElement).closest<HTMLElement>("[data-sort]");
    const table = b?.closest<HTMLTableElement>("table[data-sorts]");
    if (!b || !table || !scope.contains(table)) return;
    const name = table.dataset.sorts!;
    tableSorts.set(name, nextSort(tableSorts.get(name) ?? "", b.dataset.sort!));
    sortTables(scope);
  };
  scope.addEventListener("click", click);
  sortTables(scope);
  return () => scope.removeEventListener("click", click);
}
