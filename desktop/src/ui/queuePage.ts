import { formatAddress, goTo } from "../lib/address";
import { el, escapeHtml } from "../lib/dom";
import type { ViewId } from "../lib/stores";
import { listState, matches, PAGE_SIZES, pageOf, setPageSize } from "./listState";
import { reached, type StepState } from "./review";
import { sortButton, sortRows, wireSort, type SortKey } from "./sort";
import { pagerHtml, pagerTopHtml, refocus, wirePager } from "./pager";
import { button, emptyList, errorText, problem, type ButtonSpec } from "./parts";
import { headState, prune, tick } from "./selection";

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
  state?: "waiting" | "busy" | "done" | "failed";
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
  /** Keys a row can carry, such as what is wrong with it, for a filter beside the
   *  search that shows the rows with any of the ticked ones. */
  issues?: { label: string; names: [key: string, words: string][]; of: (row: T) => string[] };
  /** What each row can do next without opening it. */
  next: (row: T) => ButtonSpec | null;
  /** Whether a row has a page to open; every row has one when left out. */
  opens?: (row: T) => boolean;
  /** Rows that can be ticked, and what can be done to every ticked row at once.
   *  `run` answers true when it did something: the ticks are then cleared. */
  bulk?: {
    can: (row: T) => boolean;
    actions: ButtonSpec[];
    run: (action: string, rows: T[], button: HTMLButtonElement) => Promise<boolean>;
  };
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
  /** Ticked rows, by id, and the last one ticked or unticked, for shift ranges. */
  const ticked = new Set<string>();
  let anchor: string | null = null;
  const bulk = page.bulk;

  const view = el(`
    <div class="ui-page">
      <header class="ui-head"><h1>${escapeHtml(page.title)}</h1><div class="ui-actions">${page.actions.map(button).join("")}</div></header>
      <div data-slot="banner"></div>
      <div class="ui-filters"><div class="rv-stages" data-slot="stages" role="group" aria-label="Stage"></div><span class="rv-space"></span>${page.extra ?? ""}${issuesHtml(page.issues, chosenIssues(state.filters.issues))}${statusHtml(page.status, state.filters.status ?? "")}<input class="ui-field" type="search" placeholder="Search" aria-label="Search ${escapeHtml(page.many)}" data-slot="search" /><div data-slot="pager-top"></div></div>
      <div data-slot="problem"></div>
      <table class="ui-table rv-queue">
        <thead><tr>${bulk ? `<th class="rv-tick"><input type="checkbox" class="ui-check" data-pick-page aria-label="Tick every ${escapeHtml(page.many)} on this page" /></th>` : ""}${page.columns.map((c, i) => `<th scope="col" class="${c.className ?? ""}">${c.sort ? sortButton(String(i), c.title) : c.title}</th>`).join("")}<th><span class="sr-only">Next step</span></th></tr></thead>
        <tbody></tbody>
      </table>
      <div class="rv-ticked" data-slot="ticked" hidden></div>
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

  const issueMatch = (row: T): boolean => {
    const chosen = chosenIssues(state.filters.issues);
    return !chosen.length || !page.issues || page.issues.of(row).some((k) => chosen.includes(k));
  };

  const rowHtml = (row: T): string => {
    const id = page.id(row);
    const pick = !bulk
      ? ""
      : `<td class="rv-tick">${bulk.can(row) ? `<input type="checkbox" class="ui-check" data-pick aria-label="Tick ${escapeHtml(page.text(row).slice(0, 60))}"${ticked.has(id) ? " checked" : ""} />` : ""}</td>`;
    const opens = page.opens?.(row) ?? true;
    const cells = page.columns.map((c, i) => {
      const html = c.cell(row);
      return `<td class="${c.className ?? ""}">${i === 0 && opens ? `<a href="${escapeHtml(formatAddress({ view: page.view, item: id }))}">${html}</a>` : html}</td>`;
    });
    const next = page.next(row);
    return `<tr data-id="${escapeHtml(id)}"${opens ? ` class="ui-opens"` : ""}>${pick}${cells.join("")}<td class="rv-next">${next ? button(next) : ""}</td></tr>`;
  };

  /** How many are ticked, what can be done to them, and a way to tick every one
   *  the stage, status and search show. `matching`: those, in order. */
  const tickedBar = (matching: string[]): string => {
    if (!bulk || ticked.size === 0) return "";
    const more = matching.filter((id) => !ticked.has(id)).length;
    return [
      `<b>${ticked.size.toLocaleString()} ticked</b>`,
      more ? `<button type="button" class="ui-button" data-pick-all title="Tick every row the stage, status and search show, on every page">Tick all ${matching.length.toLocaleString()} shown</button>` : "",
      `<button type="button" class="ui-button" data-pick-clear title="Untick everything (Escape)">Clear</button>`,
      `<span class="rv-space"></span>`,
      ...bulk.actions.map((a) => button({ ...a, action: undefined, data: { bulk: a.action ?? "" } })),
    ].join("");
  };

  const pickRow = (id: string, on: boolean, range: boolean): void => {
    const order = bulk ? (state.rows ?? []).filter(bulk.can).map(page.id) : [];
    const shownOrder = state.order.filter((each) => order.includes(each));
    anchor = tick(ticked, shownOrder, id, on, anchor, range);
    render();
  };

  const render = (): void => {
    const all = state.rows ?? [];
    const chosen = stage();
    const rows = ordered(all.filter((r) => (!chosen || chosen.match(r)) && statusMatch(r) && issueMatch(r) && (!state.search.trim() || matches(page.text(r), state.search.trim()))));
    state.order = rows.map(page.id);
    slot("banner").innerHTML = page.banner?.() ?? "";
    paintIssues(all, chosen);
    slot("problem").innerHTML = problem(failure);

    const tab = (key: string, label: string, n: number, color = ""): string =>
      `<button type="button" data-stage="${key}" aria-pressed="${(chosen?.key ?? "") === key}">${escapeHtml(label)} <b class="${color}">${state.rows ? n.toLocaleString() : ""}</b></button>`;
    const stages = tab("", "All", all.length) + page.stages.map((s) => tab(s.key, s.label, all.filter(s.match).length, s.state ? `ui-state-${s.state}` : "")).join("");
    // A page that no longer exists, as after the last row of it was dealt with,
    // becomes the last one there is.
    const { page: at, pages, shown } = pageOf(rows, state.page, state.size);
    state.page = at;
    // Only what the stage, status and search show stays ticked, on any page: a row
    // that went, was filtered away, or can no longer be acted on (being read now)
    // is unticked, so an action never reaches a row out of sight.
    const can = bulk ? rows.filter(bulk.can).map(page.id) : [];
    if (bulk && state.rows) prune(ticked, new Set(can));
    const html = shown.map(rowHtml).join("");
    const tickedHtml = bulk ? tickedBar(can) : "";
    const head = view.querySelector<HTMLInputElement>("[data-pick-page]");
    if (head && bulk) {
      const onPage = shown.filter(bulk.can).map(page.id);
      const said = headState(ticked, onPage);
      head.checked = said === "all";
      head.indeterminate = said === "some";
      head.disabled = onPage.length === 0;
    }
    const pager = pagerHtml(at, pages, rows.length, state.size, PAGE_SIZES) + pagerTopHtml(at, pages);
    pageCount = pages;
    // It looks for changes by itself: leave the page alone when there are none,
    // and keep the focus where it was when there are.
    if (stages + html + pager + tickedHtml === drawn && body.childElementCount) return;
    drawn = stages + html + pager + tickedHtml;
    const bar = slot("ticked");
    bar.innerHTML = tickedHtml;
    bar.hidden = !tickedHtml;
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

  /** The issue filter's counts, among the stage's rows, and what it says when closed. */
  const paintIssues = (all: T[], chosen: Stage<T> | undefined): void => {
    if (!page.issues) return;
    const inStage = all.filter((r) => !chosen || chosen.match(r));
    const picked = chosenIssues(state.filters.issues);
    for (const [key] of page.issues.names) {
      const count = view.querySelector<HTMLElement>(`[data-issue-count='${CSS.escape(key)}']`);
      if (count) count.textContent = state.rows ? inStage.filter((r) => page.issues!.of(r).includes(key)).length.toLocaleString() : "";
    }
    const summary = view.querySelector<HTMLElement>("[data-slot='issues-said']");
    if (summary) summary.textContent = picked.length ? `${page.issues.label}: ${picked.map((k) => page.issues!.names.find(([n]) => n === k)?.[1] ?? k).join(", ")}` : `${page.issues.label}: any`;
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

  view.querySelector("[data-slot='issues']")?.addEventListener("change", (event) => {
    const box = event.target as HTMLInputElement;
    const picked = new Set(chosenIssues(state.filters.issues));
    if (box.dataset.issue === "") picked.clear();
    else if (box.checked) picked.add(box.dataset.issue!);
    else picked.delete(box.dataset.issue!);
    state.filters.issues = [...picked].join(",");
    view.querySelectorAll<HTMLInputElement>("[data-issue]").forEach((b) => {
      b.checked = b.dataset.issue === "" ? picked.size === 0 : picked.has(b.dataset.issue!);
    });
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

  // The issue drop-down closes on a click anywhere else.
  const closeIssues = (event: MouseEvent): void => {
    const open = view.querySelector<HTMLDetailsElement>(".rv-issues[open]");
    if (open && !open.contains(event.target as Node)) open.open = false;
  };
  document.addEventListener("click", closeIssues);

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    if (bulk && onTicks(target, event.shiftKey)) return;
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
    else if (row && (page.opens?.(row) ?? true) && !target.closest("a") && !window.getSelection()?.toString()) goTo(page.view, page.id(row));
  });

  /** The tick boxes and the bar under the table; true when the click was theirs. */
  const onTicks = (target: HTMLElement, shift: boolean): boolean => {
    if (!bulk) return false;
    const cell = target.closest<HTMLElement>("td.rv-tick");
    if (cell) {
      const box = cell.querySelector<HTMLInputElement>("[data-pick]");
      const id = cell.closest<HTMLElement>("tr[data-id]")?.dataset.id;
      // A click beside the box ticks it too; on the box the browser already has.
      if (box && id) pickRow(id, target === box ? box.checked : !box.checked, shift);
      return true;
    }
    if (target.matches("[data-pick-page]")) {
      const on = (target as HTMLInputElement).checked;
      const { shown } = pageOf(state.order, state.page, state.size);
      const can = new Set((state.rows ?? []).filter(bulk.can).map(page.id));
      for (const id of shown) if (can.has(id)) tick(ticked, [], id, on, null, false);
      anchor = null;
      render();
      return true;
    }
    if (target.closest("th.rv-tick")) return true;
    if (target.closest("[data-pick-all]")) {
      const can = new Set((state.rows ?? []).filter(bulk.can).map(page.id));
      for (const id of state.order) if (can.has(id)) ticked.add(id);
      render();
      return true;
    }
    if (target.closest("[data-pick-clear]")) {
      ticked.clear();
      anchor = null;
      render();
      return true;
    }
    const pressed = target.closest<HTMLButtonElement>("[data-bulk]");
    if (!pressed) return false;
    const rows = (state.rows ?? []).filter((r) => ticked.has(page.id(r)));
    pressed.disabled = true;
    void bulk.run(pressed.dataset.bulk!, rows, pressed).then(async (done) => {
      if (closed) return;
      if (done) {
        ticked.clear();
        anchor = null;
        await reload();
      } else pressed.disabled = false;
    });
    return true;
  };

  view.addEventListener("keydown", (event) => {
    // Escape lets go of every tick.
    if (event.key === "Escape" && ticked.size && !event.defaultPrevented) {
      ticked.clear();
      anchor = null;
      render();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const links = [...body.querySelectorAll<HTMLElement>("tr > td > a")];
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
      document.removeEventListener("click", closeIssues);
      closed = true;
      window.clearTimeout(timer);
    },
  };
}

function chosenIssues(saved: string | undefined): string[] {
  return (saved ?? "").split(",").filter(Boolean);
}

/** A drop-down of tick boxes, one per key, each with how many rows have it. */
function issuesHtml(issues: QueuePage<never>["issues"], chosen: string[]): string {
  if (!issues) return "";
  const box = (key: string, words: string, on: boolean): string =>
    `<label class="rv-issue"><input type="checkbox" class="ui-check" data-issue="${escapeHtml(key)}"${on ? " checked" : ""} /><span>${escapeHtml(words)}</span>${key ? `<b data-issue-count="${escapeHtml(key)}"></b>` : ""}</label>`;
  return `<details class="rv-issues" data-slot="issues"><summary class="ui-field" data-slot="issues-said">${escapeHtml(issues.label)}: any</summary><div class="rv-issues-list" role="group" aria-label="${escapeHtml(issues.label)}">${box("", "Any", chosen.length === 0)}${issues.names.map(([k, w]) => box(k, w, chosen.includes(k))).join("")}</div></details>`;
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
  if (e.dataset.pick !== undefined) return `tr[data-id='${CSS.escape(id)}'] [data-pick]`;
  return `tr[data-id='${CSS.escape(id)}'] ${e.dataset.action ? `[data-action='${CSS.escape(e.dataset.action)}']` : "a"}`;
}
