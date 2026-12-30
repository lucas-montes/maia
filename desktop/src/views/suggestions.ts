import { formatAddress } from "../lib/address";
import { api } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { toast } from "../lib/overlay";
import {
  confidenceWords,
  coverageRows,
  decidedWords,
  fromWords,
  KINDS,
  kindWords,
  listPath,
  NEW_INGREDIENT,
  ORIGINS,
  proposalWords,
  targetAddress,
  type Decisions,
  type Suggestion,
  type SuggestionCounts,
  type SuggestionPage,
} from "../lib/suggestions";
import { call } from "../ui/history";
import { listState, PAGE_SIZES, setPageSize } from "../ui/listState";
import { pagerHtml, pagerTopHtml, wirePager } from "../ui/pager";
import { button, emptyList, errorText, problem, section } from "../ui/parts";
import { headState, tick } from "../ui/selection";
import { newIngredientFor } from "./ingredient";

/* Suggestions, in the System group: what the matchers propose and only the
   user applies (the server's `/suggestions`). Each row says why, how sure and
   who proposed it; Accept and Reject one, or tick many. A new ingredient
   opens the ingredient form, filled; saving it links the product. Below: how
   far matching has got, and what was made of each kind of suggestion. */

const STATES: [string, string][] = [
  ["open", "Open"],
  ["accepted", "Accepted"],
  ["rejected", "Rejected"],
  ["stale", "Out of date"],
  ["all", "Every state"],
];

async function request<T>(method: "GET" | "POST" | "PUT", path: string, body?: unknown): Promise<T> {
  const res = await api.matchingRequest<T>(method, path, body);
  if (!res.success) throw new Error(res.error ?? "no answer");
  return res.data as T;
}

export function mount(root: HTMLElement): () => void {
  const state = listState<Suggestion>("suggestions");
  const f = state.filters;
  let closed = false;
  let data: SuggestionPage | null = null;
  let counts: SuggestionCounts | null = null;
  let lookup: boolean | null = null;
  let failure = "";
  let pages = 1;
  const ticked = new Set<string>();
  let anchor: string | null = null;
  let busy = false;

  const view = el(`
    <div class="ui-page">
      <header class="ui-head">
        <h1>Suggestions</h1>
        <div class="ui-actions"><label class="ui-check-label" data-slot="lookup"></label></div>
      </header>
      <div class="ui-filters" data-slot="filters"></div>
      <div data-slot="problem"></div>
      <table class="ui-table">
        <thead><tr>
          <th class="rv-tick"><input type="checkbox" class="ui-check" data-pick-page aria-label="Tick every open suggestion on this page" /></th>
          <th scope="col">About</th><th scope="col">Suggestion</th><th scope="col">Why</th>
          <th scope="col" class="ui-number">Sure</th><th scope="col">From</th>
          <th class="ui-row-actions"><span class="sr-only">Accept or reject</span></th>
        </tr></thead>
        <tbody></tbody>
      </table>
      <div class="rv-ticked" data-slot="ticked" hidden></div>
      <div data-slot="pager"></div>
      <div data-slot="empty"></div>
      <div data-slot="coverage"></div>
      <div data-slot="decided"></div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
  const body = view.querySelector("tbody") as HTMLElement;

  const select = (name: string, all: string | null, options: [string, string][]): string => {
    const chosen = f[name] ?? (all === null ? options[0][0] : "");
    const list: [string, string][] = all === null ? options : [["", all], ...options];
    return `<select class="ui-field" data-filter="${name}" aria-label="${escapeHtml(all ?? "State")}">${list
      .map(([v, w]) => `<option value="${escapeHtml(v)}"${v === chosen ? " selected" : ""}>${escapeHtml(w)}${data?.open[v] ? ` (${data.open[v]})` : ""}</option>`)
      .join("")}</select>`;
  };

  const drawControls = (): void => {
    slot("filters").innerHTML = [
      select("state", null, STATES),
      select("kind", "Every kind", KINDS),
      select("origin", "Anyone", ORIGINS),
      `<span class="ui-count" data-slot="count" aria-live="polite"></span>`,
      `<div data-slot="pager-top"></div>`,
    ].join("");
    slot("lookup").innerHTML =
      lookup === null
        ? ""
        : `<input type="checkbox" class="ui-check" data-lookup${lookup ? " checked" : ""} /> <span>Look products up on Open Food Facts</span>`;
  };

  const open = (s: Suggestion): boolean => s.state === "open";

  const rowHtml = (s: Suggestion): string => {
    const to = targetAddress(s);
    const about = escapeHtml(s.targetLabel ?? s.targetId);
    const what = `<span class="ui-note">${escapeHtml(kindWords(s.kind))}</span> ${escapeHtml(proposalWords(s))}${s.value.draft ? ` <span class="ui-note">· nutrition from Open Food Facts</span>` : ""}`;
    const actions = open(s)
      ? button({ label: s.kind === NEW_INGREDIENT ? "Make…" : "Accept", action: "accept", data: { id: s.id } }) + button({ label: "Reject", action: "reject", data: { id: s.id } })
      : `<span class="ui-note">${escapeHtml(STATES.find(([k]) => k === s.state)?.[1] ?? s.state)}</span>`;
    return `<tr data-id="${escapeHtml(s.id)}">
      <td class="rv-tick">${open(s) ? `<input type="checkbox" class="ui-check" data-pick="${escapeHtml(s.id)}" aria-label="Tick ${about}"${ticked.has(s.id) ? " checked" : ""} />` : ""}</td>
      <td>${to ? `<a class="ui-link" href="${escapeHtml(formatAddress(to))}">${about}</a>` : about}</td>
      <td>${what}</td>
      <td class="ui-note">${escapeHtml(s.reason ?? "")}</td>
      <td class="ui-number">${escapeHtml(confidenceWords(s.confidence))}</td>
      <td>${escapeHtml(fromWords(s))}</td>
      <td class="ui-row-actions"><div>${actions}</div></td>
    </tr>`;
  };

  const drawTicked = (): void => {
    const bar = slot("ticked");
    bar.hidden = ticked.size === 0;
    bar.innerHTML = ticked.size
      ? `<span>${ticked.size.toLocaleString()} ticked</span>${button({ label: "Accept", kind: "main", action: "accept-ticked" })}${button({ label: "Reject", action: "reject-ticked" })}${button({ label: "Clear", action: "clear-ticked" })}`
      : "";
    const head = view.querySelector<HTMLInputElement>("[data-pick-page]")!;
    const here = (data?.rows ?? []).filter(open).map((s) => s.id);
    const now = headState(ticked, here);
    head.checked = now === "all";
    head.indeterminate = now === "some";
    head.disabled = here.length === 0;
  };

  const coverageHtml = (): string => {
    if (!counts) return "";
    const rows = coverageRows(counts.coverage)
      .map(([label, value, of]) => `<tr><td>${escapeHtml(label)}</td><td class="ui-number">${escapeHtml(value)}</td><td class="ui-note">${escapeHtml(of)}</td></tr>`)
      .join("");
    return section("How far matching has got", `<table class="ui-table"><tbody>${rows}</tbody></table>`);
  };

  const decidedHtml = (): string => {
    if (!counts || counts.decided.length === 0) return "";
    const rows = counts.decided
      .map(
        (d) =>
          `<tr><td>${escapeHtml(kindWords(d.kind))}</td><td>${escapeHtml(fromWords(d))}</td><td class="ui-number">${d.accepted.toLocaleString()}</td><td class="ui-number">${d.rejected.toLocaleString()}</td><td class="ui-note">${escapeHtml(decidedWords(d))}</td></tr>`,
      )
      .join("");
    return section(
      "What was made of them",
      `<table class="ui-table"><thead><tr><th scope="col">Kind</th><th scope="col">From</th><th scope="col" class="ui-number">Accepted</th><th scope="col" class="ui-number">Rejected</th><th></th></tr></thead><tbody>${rows}</tbody></table>`,
    );
  };

  const render = (): void => {
    const rows = data?.rows ?? [];
    state.order = rows.map((s) => s.id);
    body.innerHTML = rows.map(rowHtml).join("");
    pages = data ? Math.max(1, Math.ceil(data.total / state.size)) : 1;
    const count = slot("count");
    if (count) count.textContent = data ? `${data.total.toLocaleString()} ${data.total === 1 ? "suggestion" : "suggestions"}` : "";
    slot("pager").innerHTML = data ? pagerHtml(state.page, pages, data.total, state.size, PAGE_SIZES) : "";
    const top = slot("pager-top");
    if (top) top.innerHTML = data ? pagerTopHtml(state.page, pages) : "";
    slot("problem").innerHTML = problem(failure);
    const blank = data !== null && rows.length === 0;
    (view.querySelector("table") as HTMLElement).hidden = blank;
    slot("empty").innerHTML = blank
      ? (f.state ?? "open") === "open"
        ? emptyList("Nothing to decide", "The matching workflows add suggestions after each reading and every night.")
        : emptyList("No suggestions here", "Pick other filters.")
      : "";
    slot("coverage").innerHTML = coverageHtml();
    slot("decided").innerHTML = decidedHtml();
    drawTicked();
  };

  const filter = () => ({ kind: f.kind, origin: f.origin, state: f.state ?? "open", page: state.page + 1, perPage: state.size });

  const load = async (): Promise<void> => {
    try {
      const [page, c, settings] = await Promise.all([
        request<SuggestionPage>("GET", listPath(filter())),
        call<SuggestionCounts>("get_suggestion_counts"),
        lookup === null ? request<{ openFoodFacts: boolean }>("GET", "/suggestions/settings").catch(() => null) : Promise.resolve(null),
      ]);
      data = page;
      counts = c;
      if (settings) lookup = settings.openFoodFacts;
      failure = "";
      const last = Math.max(0, Math.ceil(data.total / state.size) - 1);
      if (state.page > last) {
        state.page = last;
        data = await request<SuggestionPage>("GET", listPath(filter()));
      }
    } catch (e) {
      failure = `Could not load the suggestions: ${errorText(e)}`;
    }
    if (closed) return;
    drawControls();
    render();
  };

  const again = (): void => {
    state.page = 0;
    void load();
  };

  const decideOne = async (s: Suggestion, accept: boolean): Promise<void> => {
    if (accept && s.kind === NEW_INGREDIENT) {
      newIngredientFor(s);
      return;
    }
    busy = true;
    try {
      const answer = await request<{ priced?: number | null }>("POST", `/suggestions/${encodeURIComponent(s.id)}/${accept ? "accept" : "reject"}`, {});
      ticked.delete(s.id);
      toast(accept ? (answer.priced ? `Accepted; ${answer.priced} ${answer.priced === 1 ? "line" : "lines"} priced` : "Accepted") : "Rejected", "ok");
    } catch (e) {
      toast(`Not ${accept ? "accepted" : "rejected"}: ${errorText(e)}`, "err");
    } finally {
      busy = false;
    }
    if (!closed) await load();
  };

  const decideTicked = async (accept: boolean): Promise<void> => {
    const ids = [...ticked];
    if (!ids.length) return;
    busy = true;
    try {
      const answer = await request<Decisions>("POST", "/suggestions/decide", accept ? { accept: ids } : { reject: ids });
      for (const id of ids) if (!answer.refused.some((r) => r.id === id)) ticked.delete(id);
      const done = accept ? answer.accepted : answer.rejected;
      const refused = answer.refused.length ? `; ${answer.refused.length} refused: ${answer.refused[0].message}` : "";
      toast(`${done.toLocaleString()} ${accept ? "accepted" : "rejected"}${refused}`, answer.refused.length ? "err" : "ok");
    } catch (e) {
      toast(`Not done: ${errorText(e)}`, "err");
    } finally {
      busy = false;
    }
    if (!closed) await load();
  };

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const action = target.closest<HTMLElement>("[data-action]");
    if (!action || busy) return;
    const s = data?.rows.find((r) => r.id === action.dataset.id);
    switch (action.dataset.action) {
      case "accept":
        if (s) void decideOne(s, true);
        break;
      case "reject":
        if (s) void decideOne(s, false);
        break;
      case "accept-ticked":
        void decideTicked(true);
        break;
      case "reject-ticked":
        void decideTicked(false);
        break;
      case "clear-ticked":
        ticked.clear();
        render();
        break;
    }
  });

  view.addEventListener("change", (event) => {
    const target = event.target as HTMLInputElement;
    if (target.matches("[data-pick]")) {
      anchor = tick(ticked, state.order, target.dataset.pick!, target.checked, anchor, (event as unknown as MouseEvent).shiftKey ?? false);
      render();
      return;
    }
    if (target.matches("[data-pick-page]")) {
      for (const s of data?.rows.filter(open) ?? []) {
        if (target.checked) ticked.add(s.id);
        else ticked.delete(s.id);
      }
      render();
      return;
    }
    if (target.matches("[data-lookup]")) {
      const on = target.checked;
      void request("PUT", "/suggestions/settings", { openFoodFacts: on })
        .then(() => {
          lookup = on;
          toast(on ? "Products will be looked up on Open Food Facts" : "Open Food Facts lookups are off", "ok");
        })
        .catch((e) => {
          target.checked = !on;
          toast(`Not changed: ${errorText(e)}`, "err");
        });
      return;
    }
    const s = target.closest<HTMLSelectElement>("[data-filter]");
    if (!s) return;
    f[s.dataset.filter!] = s.value;
    ticked.clear();
    again();
  });

  const onKey = (event: KeyboardEvent): void => {
    if (event.key === "Escape" && ticked.size) {
      ticked.clear();
      render();
    }
  };
  document.addEventListener("keydown", onKey);

  const unPager = wirePager(view, {
    pages: () => pages,
    turn: (page) => {
      state.page = page;
      void load();
    },
    resize: (size) => {
      setPageSize("suggestions", size);
      void load();
    },
  });

  drawControls();
  void load();
  return () => {
    closed = true;
    document.removeEventListener("keydown", onKey);
    unPager();
  };
}
