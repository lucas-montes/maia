import { formatAddress, goTo } from "../lib/address";
import { el, escapeHtml } from "../lib/dom";
import type { ViewId } from "../lib/stores";
import { listState, matches, PAGE_SIZES, pageOf, setPageSize } from "./listState";
import { reached, type StepState } from "./review";
import { sortButton, sortRows, wireSort, type SortKey } from "./sort";
import { pagerHtml, pagerTopHtml, refocus, wirePager } from "./pager";
import { button, emptyList, errorText, problem, type ButtonSpec } from "./parts";

/* The list of things that go through steps: like the standard list, with a tab per
   stage, a button on each row for what comes next, and it keeps itself current.
   It shows 20 rows at a time, with Previous and Next under the table. */

export interface QueueColumn<T> {
  /** HTML, for the names above the progress dots. */
  title: string;
  cell: (row: T) => string;
  className?: string;
  /** Makes the column's name a button that orders the rows by this. */
  sort?: (row: T) => SortKey;
}

export interface Stage<T> {
  key: string;
  label: string;
  /** The color of its count. */
  state?: "waiting" | "busy" | "done";
  match: (row: T) => boolean;
}

export interface QueuePage<T> {
  view: ViewId;
  title: string;
  /** "receipts" */
  many: string;
  id: (row: T) => string;
  text: (row: T) => string;
  columns: QueueColumn<T>[];
  stages: Stage<T>[];
  /** The steps each row goes through, for the status choice beside the search:
   *  a row's status is the last step it has done. `none` names a row with none. */
  status?: { names: readonly string[]; of: (row: T) => StepState[]; none?: string };
  /** What each row can do next without opening it. */
  next: (row: T) => ButtonSpec | null;
  /** The buttons at the top, the main one last. */
  actions: ButtonSpec[];
  /** More choices beside the search, as HTML with `data-choice`. */
  extra?: string;
  onAction: (action: string, row: T | null, button: HTMLButtonElement) => void | Promise<void>;
  /** Reads the rows again, in the order to show them. */
  load: () => Promise<T[]>;
  /** How long until the next look for changes. */
  every: (rows: T[]) => number;
  /** HTML under the title: what an import is doing. */
  banner?: () => string;
  empty: { title: string; how: string };
}

export interface MountedQueue {
  /** Reads the rows again now. */
  reload: () => Promise<void>;
  /** Draws again without reading, as after the banner changed. */
  redraw: () => void;
  element: HTMLElement;
  dispose: () => void;
}

/** The stage the list opens on, for links that mean one: "5 receipts to check". */
export function openStage(view: ViewId, stage: string): void {
  const state = listState(view);
  state.filters.stage = stage;
  state.search = "";
  state.page = 0;
  goTo(view);
}

export function mountQueuePage<T>(root: HTMLElement, page: QueuePage<T>): MountedQueue {
  const state = listState<T>(page.view);
  let closed = false;
  let failure = "";
  let timer = 0;
  let drawn = "";

  const view = el(`
    <div class="ui-page">
      <header class="ui-head"><h1>${escapeHtml(page.title)}</h1><div class="ui-actions">${page.actions.map(button).join("")}</div></header>
      <div data-slot="banner"></div>
      <div class="ui-filters"><div class="rv-stages" data-slot="stages" role="group" aria-label="Stage"></div><span class="rv-space"></span>${page.extra ?? ""}${statusHtml(page.status, state.filters.status ?? "")}<input class="ui-field" type="search" placeholder="Search" aria-label="Search ${escapeHtml(page.many)}" data-slot="search" /><div data-slot="pager-top"></div></div>
      <div data-slot="problem"></div>
      <table class="ui-table rv-queue">
        <thead><tr>${page.columns.map((c, i) => `<th scope="col" class="${c.className ?? ""}">${c.sort ? sortButton(String(i), c.title) : c.title}</th>`).join("")}<th><span class="sr-only">Next step</span></th></tr></thead>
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

  const stage = (): Stage<T> | undefined => page.stages.find((s) => s.key === state.filters.stage);

  const ordered = (rows: T[]): T[] => sortRows(rows, state.filters.sort ?? "", (column) => page.columns[Number(column)]?.sort);
  const statusMatch = (row: T): boolean => {
    const chosen = state.filters.status ?? "";
    return !chosen || !page.status || reached(page.status.of(row)) === Number(chosen);
  };

  const rowHtml = (row: T): string => {
    const id = page.id(row);
    const cells = page.columns.map((c, i) => {
      const html = c.cell(row);
      return `<td class="${c.className ?? ""}">${i === 0 ? `<a href="${escapeHtml(formatAddress({ view: page.view, item: id }))}">${html}</a>` : html}</td>`;
    });
    const next = page.next(row);
    return `<tr data-id="${escapeHtml(id)}" class="ui-opens">${cells.join("")}<td class="rv-next">${next ? button(next) : ""}</td></tr>`;
  };

  const render = (): void => {
    const all = state.rows ?? [];
    const chosen = stage();
    const rows = ordered(all.filter((r) => (!chosen || chosen.match(r)) && statusMatch(r) && (!state.search.trim() || matches(page.text(r), state.search.trim()))));
    state.order = rows.map(page.id);
    slot("banner").innerHTML = page.banner?.() ?? "";
    slot("problem").innerHTML = problem(failure);

    const tab = (key: string, label: string, n: number, color = ""): string =>
      `<button type="button" data-stage="${key}" aria-pressed="${(chosen?.key ?? "") === key}">${escapeHtml(label)} <b class="${color}">${state.rows ? n.toLocaleString() : ""}</b></button>`;
    const stages = tab("", "All", all.length) + page.stages.map((s) => tab(s.key, s.label, all.filter(s.match).length, s.state ? `ui-state-${s.state}` : "")).join("");
    // A page that no longer exists, as after the last row of it was dealt with,
    // becomes the last one there is.
    const { page: at, pages, shown } = pageOf(rows, state.page, state.size);
    state.page = at;
    const html = shown.map(rowHtml).join("");
    const pager = pagerHtml(at, pages, rows.length, state.size, PAGE_SIZES) + pagerTopHtml(at, pages);
    pageCount = pages;
    // It looks for changes by itself: leave the page alone when there are none,
    // and keep the focus where it was when there are.
    if (stages + html + pager === drawn && body.childElementCount) return;
    drawn = stages + html + pager;
    const focus = focusMark(view);
    slot("stages").innerHTML = stages;
    body.innerHTML = html;
    slot("pager").innerHTML = pagerHtml(at, pages, rows.length, state.size, PAGE_SIZES);
    slot("pager-top").innerHTML = pagerTopHtml(at, pages);
    if (focus?.startsWith(".ui-pager")) refocus(view, focus);
    else if (focus) view.querySelector<HTMLElement>(focus)?.focus({ preventScroll: true });

    const blank = state.rows !== null && rows.length === 0;
    (view.querySelector("table") as HTMLElement).hidden = blank;
    slot("empty").innerHTML = !blank ? "" : all.length === 0 ? emptyList(page.empty.title, page.empty.how) : emptyList("Nothing here", "Choose another stage or status, or change the search.");
  };

  const reload = async (): Promise<void> => {
    window.clearTimeout(timer);
    try {
      state.rows = await page.load();
      failure = "";
    } catch (e) {
      failure = `Could not load the ${page.many}: ${errorText(e)}`;
    }
    if (closed) return;
    render();
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void reload(), page.every(state.rows ?? []));
  };

  view.querySelector("[data-slot='status']")?.addEventListener("change", (event) => {
    state.filters.status = (event.target as HTMLSelectElement).value;
    state.page = 0;
    render();
  });

  wireSort(
    view.querySelector("thead") as HTMLElement,
    () => state.filters.sort ?? "",
    (sort) => {
      state.filters.sort = sort;
      state.page = 0;
      render();
    },
  );

  search.addEventListener("input", () => {
    state.search = search.value;
    state.page = 0;
    render();
  });
  let pageCount = 1;
  const unwire = wirePager(view, {
    pages: () => pageCount,
    turn: (to, below) => {
      state.page = to;
      render();
      // Under the table: back up to where the new rows start.
      if (below) view.scrollIntoView({ block: "start" });
    },
    resize: (size) => {
      setPageSize(page.view, size);
      render();
    },
  });

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const tab = target.closest<HTMLElement>("[data-stage]");
    if (tab) {
      state.filters.stage = tab.dataset.stage ?? "";
      state.page = 0;
      render();
      return;
    }
    const line = target.closest<HTMLElement>("tr[data-id]");
    const row = line ? (state.rows?.find((r) => page.id(r) === line.dataset.id) ?? null) : null;
    const pressed = target.closest<HTMLButtonElement>("[data-action]");
    if (pressed) void page.onAction(pressed.dataset.action!, row, pressed);
    else if (row && !target.closest("a") && !window.getSelection()?.toString()) goTo(page.view, page.id(row));
  });

  view.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const links = [...body.querySelectorAll<HTMLElement>("td:first-child a")];
    const at = links.indexOf(event.target as HTMLElement);
    if (at < 0 && event.target !== search) return;
    event.preventDefault();
    const to = at < 0 ? (event.key === "ArrowDown" ? 0 : -1) : at + (event.key === "ArrowDown" ? 1 : -1);
    (links[to] ?? (to < 0 ? search : links[at])).focus();
  });

  render();
  void reload();
  return {
    reload,
    redraw: render,
    element: view,
    dispose: () => {
      unwire();
      closed = true;
      window.clearTimeout(timer);
    },
  };
}

function statusHtml(status: QueuePage<never>["status"], chosen: string): string {
  if (!status) return "";
  const options: [string, string][] = [["", "Every status"], ...(status.none ? [["-1", status.none] as [string, string]] : []), ...status.names.map((n, i): [string, string] => [String(i), n])];
  return `<select class="ui-field" data-slot="status" aria-label="Status">${options.map(([v, words]) => `<option value="${v}"${v === chosen ? " selected" : ""}>${escapeHtml(words)}</option>`).join("")}</select>`;
}

/** Finds the focused control again after a redraw. */
function focusMark(view: HTMLElement): string | null {
  const e = document.activeElement as HTMLElement | null;
  if (!e || !view.contains(e)) return null;
  if (e.dataset.stage !== undefined) return `[data-stage='${CSS.escape(e.dataset.stage)}']`;
  // A pager control: the same one in the pager drawn again.
  const nav = e.closest(".ui-pager, .ui-pager-top");
  if (nav) {
    const where = nav.classList.contains("ui-pager-top") ? ".ui-pager-top" : ".ui-pager";
    if (e.dataset.pageJump !== undefined) return `${where} [data-page-jump]`;
    if (e.dataset.pageSize !== undefined) return `${where} [data-page-size]`;
    return e.dataset.step ? `${where} [data-step='${e.dataset.step}']` : `${where} [aria-current='page']`;
  }
  const id = e.closest<HTMLElement>("tr[data-id]")?.dataset.id;
  if (!id) return null;
  return `tr[data-id='${CSS.escape(id)}'] ${e.dataset.action ? `[data-action='${CSS.escape(e.dataset.action)}']` : "a"}`;
}
