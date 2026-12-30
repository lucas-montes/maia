import { type Address, formatAddress, goTo, NEW_ITEM } from "../lib/address";
import { el, escapeHtml } from "../lib/dom";
import { guardForm, mayLeave } from "../lib/leave";
import { confirmDialog } from "../lib/overlay";
import type { ViewId } from "../lib/stores";
import { cellField, rawValues, readValues, showErrors, type Field, type Values } from "./form";
import { listState, matches, PAGE, PAGE_SIZES, pageOf, setPageSize } from "./listState";
import { sortButton, sortRows, wireSort, type SortKey } from "./sort";
import { pagerHtml, pagerTopHtml, wirePager } from "./pager";
import { DEFAULT_RANGE, parseRange, rangeHtml, wireRange, type DayRange } from "./range";
import { button, emptyList, errorText, phoneNote, problem, type ButtonSpec } from "./parts";

export interface Column<T> {
  title: string;
  /** The cell, as HTML. */
  cell: (row: T) => string;
  number?: boolean;
  /** Leaves the table when the page gets narrow: "narrow" first at about 700 px,
   *  "medium" already at about 900 px. */
  hide?: "narrow" | "medium";
  /** In-place lists: the field this column becomes while its row is edited. */
  field?: string;
  /** Makes the column's name a button that orders the rows by this. */
  sort?: (row: T) => SortKey;
}

export interface Filter<T> {
  name: string;
  /** The choice that filters nothing: "All stores". Without it one of the
   *  options is always chosen, the first unless `initialFilters` says. */
  all?: string;
  /** What it chooses, for screen readers, when there is no `all`: "Nutrient". */
  label?: string;
  options: (rows: T[]) => [value: string, words: string][];
  match: (row: T, value: string) => boolean;
}

/** Small items, created and edited in their row. */
export interface InPlace<T> {
  /** The fields of a row, or of a new one. */
  fields: (row: T | null) => Field[];
  create?: (values: Values) => Promise<unknown>;
  update?: (row: T, values: Values) => Promise<unknown>;
  /** Asks first, with `consequence` as what else goes. */
  remove?: { consequence: (row: T) => string; run: (row: T) => Promise<unknown> };
}

export interface Group {
  key: string;
  title: string;
  /** On the right, such as a day's total. */
  detail?: string;
}

export interface ListPage<T> {
  view: ViewId;
  title: string;
  /** "ingredient", "ingredients": for the count. */
  noun: [one: string, many: string] | (() => [one: string, many: string]);
  columns: Column<T>[];
  id: (row: T) => string;
  load: () => Promise<T[]>;
  /** The group a row is in, null for none. Its heading is drawn where the key
   *  changes, so `load` returns the rows of a group together. */
  group?: (row: T) => Group | null;
  /** Words after the count while nothing is filtered: "13 trained". */
  countNote?: (rows: T[]) => string;
  /** What the search looks in. */
  text: (row: T) => string;
  filters?: Filter<T>[];
  empty: { title: string; how: string };
  /** The main button's words; null on pages the phone manages. */
  create: string | null;
  /** Without a main button: why, when it is not that the phone manages it. */
  note?: string;
  /** Rows are edited where they are, instead of opening a page of their own. */
  inPlace?: InPlace<T>;
  /** Buttons of the page's own on a row, before Edit and Delete. */
  rowButtons?: (row: T) => ButtonSpec[];
  /** Runs one of those; the list reloads after it. */
  onRowAction?: (action: string, row: T) => Promise<unknown>;
  /** The filters' choices the first time the list is shown. */
  initialFilters?: Record<string, string>;
  /** Between the title and the search, such as a chart of every row. Drawn each
   *  time the rows load; `mount` gets it on screen and returns its cleanup. */
  above?: { html: (rows: T[], range: DayRange | null) => string; mount?: (element: HTMLElement, rows: T[], range: DayRange | null) => void | (() => void) };
  /** A range of days under the title that the list, the count and `above`
   *  follow; `at` is when the row happened. Kept in the filters as `range`. */
  range?: { at: (row: T) => number };
  /** A page of rows at a time, with the page numbers and how many rows a page
   *  shows (D17). Every list is paged; false draws more while scrolling. */
  paged?: boolean;
  /** False: no search field, for lists with nothing to search in. */
  search?: boolean;
  /** False: the rows open nothing. */
  opens?: boolean;
  /** Where a row opens, when not its own item on this page. */
  address?: (row: T) => Address;
}

/** The standard list: a title and the main button, search and filters, and a
 *  table whose rows open their item or are edited in place. */
export function mountListPage<T>(root: HTMLElement, page: ListPage<T>): () => void {
  const state = listState<T>(page.view);
  if (state.rows === null) for (const [name, value] of Object.entries(page.initialFilters ?? {})) if (!(name in state.filters)) state.filters[name] = value;
  const edit = page.inPlace;
  // In-place rows and rows with buttons of their own have a column for them.
  const tools = Boolean(edit || page.rowButtons);
  const opens = !edit && page.opens !== false;
  const noun = (): [string, string] => (typeof page.noun === "function" ? page.noun() : page.noun);
  const addressOf = (row: T): Address => page.address?.(row) ?? { view: page.view, item: page.id(row) };
  const width = page.columns.length + (tools ? 1 : 0);
  let closed = false;
  let failure = "";

  const view = el(`
    <div class="ui-page">
      <header class="ui-head">
        <h1>${escapeHtml(page.title)}</h1>
        ${page.create !== null ? button({ label: page.create, kind: "main", action: "new" }) : page.note ? `<span class="ui-note">${escapeHtml(page.note)}</span>` : phoneNote}
      </header>
      <div data-slot="range"></div>
      <div data-slot="above"></div>
      <div class="ui-filters">
        <input class="ui-field" type="search" placeholder="Search" aria-label="Search ${escapeHtml(noun()[1])}" data-slot="search"${page.search === false ? " hidden" : ""} />
        ${(page.filters ?? []).map((f) => `<select class="ui-field" data-filter="${escapeHtml(f.name)}" aria-label="${escapeHtml(f.all ?? f.label ?? f.name)}"></select>`).join("")}
        <span class="ui-count" data-slot="count" aria-live="polite"></span>
        <div data-slot="pager-top"></div>
      </div>
      <div data-slot="problem"></div>
      <table class="ui-table">
        <thead><tr>${page.columns.map((c, i) => `<th scope="col" class="${cellClass(c)}">${c.sort ? sortButton(String(i), escapeHtml(c.title)) : escapeHtml(c.title)}</th>`).join("")}${tools ? `<th class="ui-row-actions"><span class="sr-only">Actions</span></th>` : ""}</tr></thead>
        <tbody></tbody>
      </table>
      <div data-slot="pager"></div>
      <div data-slot="empty"></div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
  const body = view.querySelector("tbody") as HTMLElement;
  const search = slot("search") as HTMLInputElement;
  search.value = state.search;

  // ---- Rows ----

  // ---- Range ----

  const range = (): DayRange | null => {
    if (!page.range) return null;
    const times = (state.rows ?? []).map(page.range.at);
    return parseRange(state.filters.range ?? DEFAULT_RANGE, Date.now(), times.length ? Math.min(...times) : null);
  };
  const inRange = (row: T, r: DayRange | null): boolean => !r || !page.range || (page.range.at(row) >= r.from && page.range.at(row) < r.to);
  // Drawn only when the range or the rows change, so a date field keeps its focus.
  const drawRange = (): void => {
    const r = range();
    if (r) slot("range").innerHTML = rangeHtml(state.filters.range ?? DEFAULT_RANGE, r, Date.now());
  };

  // A chosen order puts the rows out of their groups, so the groups are not drawn.
  const sorted = (): boolean => !!state.filters.sort && !!page.columns[Number(state.filters.sort.split(":")[0])]?.sort;
  const visible = (): T[] => {
    const r = range();
    return sortRows(
      (state.rows ?? []).filter(
        (row) =>
          inRange(row, r) &&
          (page.filters ?? []).every((f) => !state.filters[f.name] || f.match(row, state.filters[f.name])) &&
          (!state.search.trim() || matches(page.text(row), state.search.trim())),
      ),
      state.filters.sort ?? "",
      (column) => page.columns[Number(column)]?.sort,
    );
  };

  const rowHtml = (row: T): string => {
    const id = escapeHtml(page.id(row));
    const cells = page.columns.map((c, i) => {
      const html = c.cell(row);
      // The first cell is the link, so a row can be reached with the keyboard.
      const link = i === 0 && opens;
      return `<td class="${cellClass(c)}">${link ? `<a href="${escapeHtml(formatAddress(addressOf(row)))}">${html}</a>` : html}</td>`;
    });
    const buttons: ButtonSpec[] = [
      ...(page.rowButtons?.(row) ?? []),
      ...(edit?.update ? [{ label: "Edit", action: "edit" }] : []),
      ...(edit?.remove ? [{ label: "Delete", kind: "danger" as const, action: "remove" }] : []),
    ];
    if (tools) cells.push(`<td class="ui-row-actions">${buttons.length ? `<div>${buttons.map(button).join("")}</div>` : ""}</td>`);
    return `<tr data-id="${id}"${opens ? ` class="ui-opens"` : ""}>${cells.join("")}</tr>`;
  };

  const groupHtml = (g: Group): string =>
    `<tr class="ui-group"><th scope="rowgroup" colspan="${width}"><div><span>${escapeHtml(g.title)}</span>${g.detail ? `<span>${escapeHtml(g.detail)}</span>` : ""}</div></th></tr>`;

  const render = (): void => {
    for (const f of page.filters ?? []) {
      const select = view.querySelector<HTMLSelectElement>(`[data-filter='${CSS.escape(f.name)}']`)!;
      const options: [string, string][] = [...(f.all === undefined ? [] : [["", f.all] as [string, string]]), ...f.options(state.rows ?? [])];
      const chosen = state.filters[f.name] ?? "";
      select.innerHTML = options.map(([v, words]) => `<option value="${escapeHtml(v)}">${escapeHtml(words)}</option>`).join("");
      // A choice that is gone, such as a deleted store, filters nothing, or
      // falls back to the first one where something must be chosen.
      if (state.rows && !options.some(([v]) => v === chosen)) {
        if (f.all === undefined && options.length) state.filters[f.name] = options[0][0];
        else delete state.filters[f.name];
      }
      select.value = state.filters[f.name] ?? "";
    }
    const rows = visible();
    state.order = rows.map(page.id);
    // A filter without an "all" choice, and the range, pick which list this is,
    // so the count is of that list.
    const r = range();
    const total = (state.rows ?? []).filter((row) => inRange(row, r) && (page.filters ?? []).every((f) => f.all !== undefined || !state.filters[f.name] || f.match(row, state.filters[f.name]))).length;
    const counted = (n: number): string => `${n.toLocaleString()} ${noun()[n === 1 ? 0 : 1]}`;
    slot("count").textContent = !state.rows ? "" : rows.length === total ? [counted(total), total ? page.countNote?.(state.rows) : ""].filter(Boolean).join(", ") : `${rows.length.toLocaleString()} of ${counted(total)}`;

    const paging = page.paged !== false ? pageOf(rows, state.page, state.size) : null;
    if (paging) state.page = paging.page;
    // A group that began on the page before starts this one again, so said.
    const before = paging && paging.page > 0 ? rows[paging.page * state.size - 1] : undefined;
    const grouping = sorted() ? undefined : page.group;
    let group: string | null = before === undefined ? null : (grouping?.(before)?.key ?? null);
    let first = true;
    body.innerHTML = (paging ? paging.shown : rows.slice(0, state.drawn))
      .map((row) => {
        const g = grouping?.(row) ?? null;
        const goesOn = first && g !== null && g.key === group;
        first = false;
        const heading = goesOn ? groupHtml({ ...g, title: `${g.title}, continued` }) : g && g.key !== group ? groupHtml(g) : "";
        group = g?.key ?? null;
        return heading + rowHtml(row);
      })
      .join("");
    if (editor) placeEditor(editor);
    slot("pager").innerHTML = paging ? pagerHtml(paging.page, paging.pages, rows.length, state.size, PAGE_SIZES) : "";
    slot("pager-top").innerHTML = paging ? pagerTopHtml(paging.page, paging.pages) : "";
    pages = paging?.pages ?? 1;
    slot("problem").innerHTML = problem(failure);
    const blank = state.rows !== null && rows.length === 0 && !editor;
    (view.querySelector("table") as HTMLElement).hidden = blank;
    slot("empty").innerHTML = !blank
      ? ""
      : state.rows!.length === 0
        ? emptyList(page.empty.title, page.empty.how)
        : total === 0 && r
          ? emptyList(`No ${noun()[1]} in this range`, "Pick a longer range or other dates.")
          : total === 0
            ? emptyList(page.empty.title, page.empty.how)
            : emptyList("Nothing matches", "Change the search or the filters.");
    more.disconnect();
    const last = body.lastElementChild;
    if (last && !paging && rows.length > state.drawn) more.observe(last);
  };

  let disposeAbove: void | (() => void);
  const showAbove = (): void => {
    if (!page.above || !state.rows) return;
    disposeAbove?.();
    const holder = slot("above");
    const r = range();
    holder.innerHTML = page.above.html(state.rows, r);
    disposeAbove = page.above.mount?.(holder, state.rows, r);
  };

  // Long lists are drawn as they are scrolled.
  const more = new IntersectionObserver((seen) => {
    if (!seen.some((s) => s.isIntersecting)) return;
    state.drawn += PAGE;
    render();
  });

  const load = async (): Promise<void> => {
    try {
      const rows = await page.load();
      failure = "";
      state.rows = rows;
    } catch (e) {
      failure = `Could not load the ${noun()[1]}: ${errorText(e)}`;
    }
    if (closed) return;
    drawRange();
    showAbove();
    render();
  };

  const look = (): void => {
    state.drawn = PAGE;
    state.page = 0;
    render();
  };
  search.addEventListener("input", () => {
    state.search = search.value;
    look();
  });
  wireSort(
    view.querySelector("thead") as HTMLElement,
    () => state.filters.sort ?? "",
    (sort) => {
      state.filters.sort = sort;
      look();
    },
  );
  view.addEventListener("change", (event) => {
    const select = (event.target as HTMLElement).closest<HTMLSelectElement>("[data-filter]");
    if (!select) return;
    state.filters[select.dataset.filter!] = select.value;
    look();
  });

  // ---- Editing in place ----

  interface Editor {
    /** Null for a new row. */
    row: T | null;
    fields: Field[];
    line: HTMLElement;
    errors: HTMLElement;
    release: () => void;
    busy: boolean;
  }
  let editor: Editor | null = null;

  const placeEditor = (e: Editor): void => {
    const old = e.row && body.querySelector(`tr[data-id='${CSS.escape(page.id(e.row))}']`);
    if (old) old.replaceWith(e.line, e.errors);
    else body.prepend(e.line, e.errors);
  };

  const openEditor = async (row: T | null): Promise<void> => {
    if (!edit || editor?.busy || !(await mayLeave())) return;
    closeEditor();
    const fields = edit.fields(row);
    const cells = page.columns.map((c) => {
      const f = fields.find((x) => x.name === c.field);
      return `<td class="${cellClass({ ...c, hide: f ? undefined : c.hide })}">${f ? cellField(f) : row ? c.cell(row) : ""}</td>`;
    });
    const tbody = el(
      `<table><tbody><tr class="ui-editing">${cells.join("")}<td class="ui-row-actions"><div>${button({ label: "Cancel", action: "cancel" })}${button({ label: "Save", kind: "main", action: "save" })}</div></td></tr>
      <tr class="ui-editing-errors"><td colspan="${width}"></td></tr></tbody></table>`,
    ).firstElementChild as HTMLElement;
    const [line, errors] = [...tbody.children] as HTMLElement[];
    const before = JSON.stringify(rawValues(line));
    editor = { row, fields, line, errors, busy: false, release: guardForm(() => JSON.stringify(rawValues(line)) !== before) };
    render();
    line.querySelector<HTMLElement>(".ui-field")?.focus();
  };

  const closeEditor = (): void => {
    editor?.release();
    editor = null;
  };

  const saveEditor = async (): Promise<void> => {
    const e = editor;
    if (!e || !edit || e.busy) return;
    const cell = e.errors.firstElementChild as HTMLElement;
    const result = readValues(e.fields, rawValues(e.line));
    const errors = "errors" in result ? result.errors : {};
    showErrors(e.line, errors);
    cell.textContent = e.fields.filter((f) => f.name in errors).map((f) => `${f.label}: ${errors[f.name]}`).join(" · ");
    if ("errors" in result) return;
    e.busy = true;
    const save = e.line.querySelector<HTMLButtonElement>("[data-action='save']")!;
    save.disabled = true;
    try {
      await (e.row ? edit.update?.(e.row, result.values) : edit.create?.(result.values));
      if (closed) return;
      closeEditor();
      await load();
    } catch (error) {
      e.busy = false;
      save.disabled = false;
      cell.textContent = `Not saved: ${errorText(error)}`;
    }
  };

  const cancelEditor = async (ask: boolean): Promise<void> => {
    if (!editor || editor.busy || (ask && !(await mayLeave()))) return;
    closeEditor();
    render();
  };

  const removeRow = async (row: T): Promise<void> => {
    if (!edit?.remove || !(await confirmDialog(`Delete this ${noun()[0]}?`, edit.remove.consequence(row)))) return;
    try {
      await edit.remove.run(row);
      await load();
    } catch (e) {
      failure = `Not deleted: ${errorText(e)}`;
      if (!closed) render();
    }
  };

  const rowAction = async (action: string, row: T): Promise<void> => {
    try {
      await page.onRowAction!(action, row);
      if (!closed) await load();
    } catch (e) {
      failure = errorText(e);
      if (!closed) render();
    }
  };

  // ---- Interaction ----

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const action = target.closest<HTMLElement>("[data-action]")?.dataset.action;
    const line = target.closest<HTMLElement>("tr[data-id]");
    const row = line && state.rows?.find((r) => page.id(r) === line.dataset.id);
    if (action === "new") {
      if (edit) void openEditor(null);
      else goTo(page.view, NEW_ITEM);
    } else if (action === "save") void saveEditor();
    else if (action === "cancel") void cancelEditor(false);
    else if (action === "edit" && row) void openEditor(row);
    else if (action === "remove" && row) void removeRow(row);
    else if (action && row && page.onRowAction) void rowAction(action, row);
    else if (row && opens && !target.closest("a, button") && !window.getSelection()?.toString()) {
      const to = addressOf(row);
      goTo(to.view, to.item);
    }
  });

  view.addEventListener("keydown", (event) => {
    const target = event.target as HTMLElement;
    if (editor?.line.contains(target)) {
      if (event.key === "Enter" && !target.closest("button")) {
        event.preventDefault();
        void saveEditor();
      } else if (event.key === "Escape") {
        event.preventDefault();
        void cancelEditor(true);
      }
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const links = [...body.querySelectorAll<HTMLElement>("tr.ui-opens a")];
    const at = links.indexOf(target);
    if (at < 0 && target !== search) return;
    event.preventDefault();
    const to = at < 0 ? (event.key === "ArrowDown" ? 0 : -1) : at + (event.key === "ArrowDown" ? 1 : -1);
    (links[to] ?? (to < 0 ? search : links[at])).focus();
  });

  let pages = 1;
  const unwire = wirePager(view, {
    pages: () => pages,
    turn: (to, below) => {
      state.page = to;
      render();
      // Under the table: back up to where the new rows start.
      if (below) view.querySelector("table")?.scrollIntoView({ block: "start" });
    },
    resize: (size) => {
      setPageSize(page.view, size);
      render();
    },
  });

  const unwireRange = page.range
    ? wireRange(
        slot("range"),
        () => range()!,
        (value) => {
          state.filters.range = value;
          drawRange();
          showAbove();
          look();
        },
      )
    : () => {};

  drawRange();
  showAbove();
  render();
  void load();
  return () => {
    closed = true;
    unwire();
    unwireRange();
    disposeAbove?.();
    more.disconnect();
    closeEditor();
  };
}

function cellClass(c: Pick<Column<never>, "number" | "hide">): string {
  return [c.number ? "ui-number" : "", c.hide ? `ui-hide-${c.hide}` : ""].join(" ").trim();
}
