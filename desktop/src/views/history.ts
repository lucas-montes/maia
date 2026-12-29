import { formatAddress, goTo } from "../lib/address";
import type { Envelope } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { invoke } from "@tauri-apps/api/core";
import {
  changeSentence,
  fieldRows,
  ITEM_KINDS,
  itemAddress,
  kindPrefix,
  kindWords,
  undoWords,
  whenWords,
  type HistoryDetail,
  type HistoryEntry,
  type HistoryFilter,
  type HistoryPage,
} from "../lib/history";
import { call, changeHref, itemCell, setCameFrom, takeCameFrom, undoCell, undoChange, whoHtml } from "../ui/history";
import { listState, neighbours, PAGE_SIZES, setPageSize } from "../ui/listState";
import { pagerHtml, pagerTopHtml, wirePager } from "../ui/pager";
import { button, emptyList, errorText, path, problem, section } from "../ui/parts";
import { DEFAULT_RANGE, parseRange, rangeHtml, wireRange } from "../ui/range";

/* History, in the System group: every change, who made it and when, with
   Undo where the server can take it back; and apart, what happened (readings
   that ended, files that came in). A change opens on its own page, whose
   way back returns to the list as it was left, or to the item it was opened
   from. */

// ---- The list ----

const WHO: [string, string][] = [
  ["user", "You"],
  ["rule", "Rules"],
  ["model", "Models"],
  ["system", "System"],
];

function mountList(root: HTMLElement): () => void {
  const state = listState<HistoryEntry>("history");
  const f = state.filters;
  const show = (): "change" | "signal" => (f.show === "signal" ? "signal" : "change");
  let closed = false;
  let data: HistoryPage | null = null;
  let failure = "";
  let pages = 1;

  const view = el(`
    <div class="ui-page">
      <header class="ui-head">
        <h1>History</h1>
        <div class="ui-switch" role="group" aria-label="Show" data-slot="show"></div>
      </header>
      <div data-slot="range"></div>
      <div class="ui-filters" data-slot="filters"></div>
      <div data-slot="problem"></div>
      <table class="ui-table">
        <thead><tr><th scope="col">When</th><th scope="col">Item</th><th scope="col">What changed</th><th scope="col">Who</th><th class="ui-row-actions"><span class="sr-only">Undo</span></th></tr></thead>
        <tbody></tbody>
      </table>
      <div data-slot="pager"></div>
      <div data-slot="empty"></div>
      <p class="ui-note" data-slot="kept"></p>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
  const body = view.querySelector("tbody") as HTMLElement;

  const range = () => parseRange(f.range ?? DEFAULT_RANGE, Date.now(), null);

  const filter = (): HistoryFilter => {
    const all = (f.range ?? DEFAULT_RANGE) === "all";
    const r = range();
    return {
      class: show(),
      subject: f.subject || undefined,
      kind: f.kind || undefined,
      actor: f.actor || undefined,
      model: f.model || undefined,
      from: all ? undefined : r.from,
      to: all ? undefined : r.to,
      page: state.page + 1,
      perPage: state.size,
    };
  };

  const select = (name: string, all: string, options: [string, string][]): string => {
    const chosen = f[name] ?? "";
    const known = options.some(([v]) => v === chosen) || chosen === "";
    const list: [string, string][] = [["", all], ...options, ...(known ? [] : [[chosen, chosen] as [string, string]])];
    return `<select class="ui-field" data-filter="${name}" aria-label="${escapeHtml(all)}">${list.map(([v, w]) => `<option value="${escapeHtml(v)}"${v === chosen ? " selected" : ""}>${escapeHtml(w)}</option>`).join("")}</select>`;
  };

  const kindOptions = (): [string, string][] =>
    (data?.kinds ?? []).filter((k) => !f.subject || k.startsWith(kindPrefix(f.subject))).map((k) => [k, kindWords(k)]);

  const drawControls = (): void => {
    slot("show").innerHTML = (
      [
        ["change", "Changes"],
        ["signal", "What happened"],
      ] as const
    )
      .map(([v, w]) => `<button type="button" data-show="${v}" aria-pressed="${show() === v}">${w}</button>`)
      .join("");
    slot("range").innerHTML = rangeHtml(f.range ?? DEFAULT_RANGE, range(), Date.now());
    slot("filters").innerHTML = [
      select(
        "subject",
        "Every kind of item",
        ITEM_KINDS.map(([t, w]) => [t, w]),
      ),
      show() === "change" ? select("kind", "Every change", kindOptions()) : "",
      show() === "change" ? select("actor", "Anyone", WHO) : "",
      show() === "change" && (data?.models.length ?? 0) > 0 ? select("model", "Any model", (data?.models ?? []).map((m) => [m, m])) : "",
      `<span class="ui-count" data-slot="count" aria-live="polite"></span>`,
      `<div data-slot="pager-top"></div>`,
    ].join("");
  };

  const rowHtml = (e: HistoryEntry): string => {
    const what = `<a href="${escapeHtml(changeHref(e.id))}" data-open="${escapeHtml(e.id)}">${escapeHtml(changeSentence(e))}</a>`;
    return `<tr data-id="${escapeHtml(e.id)}"${e.undoneAt !== null ? ` class="ui-undone"` : ""}>
      <td class="ui-note">${escapeHtml(whenWords(e.at))}</td>
      <td>${itemCell(e)}</td>
      <td>${what}</td>
      <td>${whoHtml(e)}</td>
      <td class="ui-row-actions"><div>${show() === "change" ? undoCell(e) : ""}</div></td>
    </tr>`;
  };

  const render = (): void => {
    const rows = data?.rows ?? [];
    state.order = rows.map((e) => e.id);
    body.innerHTML = rows.map(rowHtml).join("");
    pages = data ? Math.max(1, Math.ceil(data.total / state.size)) : 1;
    const count = slot("count");
    if (count) count.textContent = data ? `${data.total.toLocaleString()} ${show() === "change" ? (data.total === 1 ? "change" : "changes") : data.total === 1 ? "event" : "events"}` : "";
    slot("pager").innerHTML = data ? pagerHtml(state.page, pages, data.total, state.size, PAGE_SIZES) : "";
    const top = slot("pager-top");
    if (top) top.innerHTML = data ? pagerTopHtml(state.page, pages) : "";
    slot("problem").innerHTML = problem(failure);
    const blank = data !== null && rows.length === 0;
    (view.querySelector("table") as HTMLElement).hidden = blank;
    (view.querySelector("thead th:nth-child(3)") as HTMLElement).textContent = show() === "change" ? "What changed" : "What happened";
    slot("empty").innerHTML = blank
      ? show() === "change"
        ? emptyList("No changes here", "Pick a longer range or other filters.")
        : emptyList("Nothing happened here", "What happened is kept for 30 days.")
      : "";
    slot("kept").textContent = show() === "signal" ? "What happened is kept for 30 days, then removed once every workflow has handled it. Changes are kept forever." : "";
  };

  const load = async (): Promise<void> => {
    try {
      data = await call<HistoryPage>("list_history", { filter: filter() });
      failure = "";
      // A page past the end, after the filters narrowed: the last one.
      const last = Math.max(0, Math.ceil(data.total / state.size) - 1);
      if (state.page > last) {
        state.page = last;
        data = await call<HistoryPage>("list_history", { filter: filter() });
      }
    } catch (e) {
      failure = `Could not load the history: ${errorText(e)}`;
    }
    if (closed) return;
    drawControls();
    render();
  };

  const again = (): void => {
    state.page = 0;
    void load();
  };

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const shown = target.closest<HTMLElement>("[data-show]")?.dataset.show;
    if (shown) {
      if (shown !== show()) {
        f.show = shown;
        data = null;
        again();
      }
      return;
    }
    if (target.closest("[data-open]")) setCameFrom(null);
    const undo = target.closest<HTMLElement>("[data-action='undo']")?.dataset.id;
    const entry = data?.rows.find((e) => e.id === undo);
    if (entry)
      void undoChange(entry).then((done) => {
        if (done && !closed) void load();
      });
  });
  view.addEventListener("change", (event) => {
    const s = (event.target as HTMLElement).closest<HTMLSelectElement>("[data-filter]");
    if (!s) return;
    f[s.dataset.filter!] = s.value;
    if (s.dataset.filter === "subject") delete f.kind;
    again();
  });
  const unRange = wireRange(slot("range"), range, (value) => {
    f.range = value;
    again();
  });
  const unPager = wirePager(view, {
    pages: () => pages,
    turn: (page) => {
      state.page = page;
      void load();
    },
    resize: (size) => {
      setPageSize("history", size);
      void load();
    },
  });

  drawControls();
  void load();
  return () => {
    closed = true;
    unRange();
    unPager();
  };
}

// ---- One change ----

function mountChange(root: HTMLElement, id: string): () => void {
  let closed = false;
  const from = takeCameFrom();
  const listHref = formatAddress({ view: "history", item: null });
  const view = el(`<div class="ui-page ui-item"></div>`);
  root.replaceChildren(view);

  const heading = (title: string): string => path("History", listHref, title);

  const draw = (d: HistoryDetail | null, failure = ""): void => {
    if (!d) {
      view.innerHTML = `<header class="ui-head">${heading(failure ? "Not loaded" : "Not found")}</header>${failure ? problem(failure) : emptyList("This change is not in the history", "Signals are removed after 30 days; changes are kept.")}`;
      return;
    }
    const e = d.entry;
    const order = from ? from.order : listState("history").order;
    const { previous, next } = neighbours(order, id);
    const step = (label: string, to: string | null): string => button({ label, action: "step", disabled: to === null, data: { to: to ?? "" } });
    const back = from ? `Back to ${from.label}` : "Back to History";
    const to = itemAddress(e.otherTable, e.otherId);
    const rows = fieldRows(e);
    const facts = [
      ["When", escapeHtml(new Date(e.at).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }))],
      ["Item", `${itemCell(e)}`],
      ...(e.otherLabel ? [["About", to ? `<a class="ui-link" href="${escapeHtml(formatAddress(to))}">${escapeHtml(e.otherLabel)}</a>` : escapeHtml(e.otherLabel)]] : []),
      ["Who", whoHtml(e)],
      ...(e.runId ? [["Part of", `<span class="ui-note">run ${escapeHtml(e.runId)}</span>`]] : []),
      ...(e.class === "change" ? [["State", e.undoneAt !== null ? `Undone ${escapeHtml(whenWords(e.undoneAt))}` : `<span class="ui-state ui-state-done">Stands</span>`]] : []),
    ]
      .map(([label, value]) => `<dt>${escapeHtml(label)}</dt><dd>${value}</dd>`)
      .join("");
    const changed = rows.length
      ? `<table class="ui-table"><thead><tr><th scope="col">Field</th><th scope="col">Before</th><th scope="col">After</th></tr></thead><tbody>${rows
          .map((r) => `<tr><td>${escapeHtml(r.field)}</td><td class="ui-note">${escapeHtml(r.before || "none")}</td><td>${escapeHtml(r.after || "none")}</td></tr>`)
          .join("")}</tbody></table>`
      : `<p class="ui-note">${escapeHtml(changeSentence(e))}.</p>`;
    const undo = e.undo ? section("What Undo does", `<p>${escapeHtml(undoWords(e))}</p>`) : "";
    const withIt = d.with.length
      ? section(
          "Made with it",
          `<table class="ui-table"><thead><tr><th scope="col">Change</th><th scope="col">Who</th><th class="ui-row-actions"><span class="sr-only">Undo</span></th></tr></thead><tbody>${d.with
            .map(
              (w) =>
                `<tr data-id="${escapeHtml(w.id)}"><td><a href="${escapeHtml(changeHref(w.id))}" data-open="${escapeHtml(w.id)}">${escapeHtml(changeSentence(w))}</a></td><td>${whoHtml(w)}</td><td class="ui-row-actions"><div>${undoCell(w)}</div></td></tr>`,
            )
            .join("")}</tbody></table><p class="ui-note">The other changes of the same moment on this item. Each has its own Undo.</p>`,
        )
      : "";
    view.innerHTML = `
      <header class="ui-head">
        ${heading(changeSentence(e))}
        <div class="ui-actions">
          ${button({ label: back, action: "back", data: { to: from ? from.href : listHref } })}
          ${previous || next ? step("Previous", previous) + step("Next", next) : ""}
          ${e.undo ? button({ label: "Undo", kind: "main", action: "undo", data: { id: e.id } }) : ""}
        </div>
      </header>
      <div class="ui-details history-change">
        <div class="history-about">${section("About this change", `<dl class="ui-facts">${facts}</dl>`)}</div>
        <div class="history-rest">${section(e.class === "change" ? "What changed" : "What happened", changed)}${undo}${withIt}</div>
      </div>`;
  };

  let detail: HistoryDetail | null = null;
  const load = async (): Promise<void> => {
    try {
      const res = await invoke<Envelope<HistoryDetail>>("get_history_event", { id });
      if (!res.success && !res.error?.endsWith("not found")) throw new Error(res.error ?? "no answer");
      detail = res.success ? (res.data ?? null) : null;
      if (!closed) draw(detail);
    } catch (e) {
      if (!closed) draw(null, `Could not load this change: ${errorText(e)}`);
    }
  };

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const backTo = target.closest<HTMLElement>("[data-action='back']")?.dataset.to;
    if (backTo) {
      window.location.hash = backTo;
      return;
    }
    const step = target.closest<HTMLButtonElement>("[data-action='step']");
    if (step?.dataset.to) {
      setCameFrom(from);
      goTo("history", step.dataset.to);
      return;
    }
    // A change made with this one keeps the same way back.
    if (target.closest("[data-open]")) setCameFrom(from);
    const undoId = target.closest<HTMLElement>("[data-action='undo']")?.dataset.id;
    const entry = detail && [detail.entry, ...detail.with].find((e) => e.id === undoId);
    if (entry)
      void undoChange(entry).then((done) => {
        if (done && !closed) void load();
      });
  });

  void load();
  return () => {
    closed = true;
  };
}

export function mount(root: HTMLElement, item: string | null): () => void {
  return item === null ? mountList(root) : mountChange(root, item);
}
