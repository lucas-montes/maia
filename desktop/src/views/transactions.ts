import { formatAddress } from "../lib/address";
import { api, isEnvelopeFailure, unwrapList, type FinanceTransaction } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { cents, inOut, median, monthName, monthOf, netEffect, parts, purposeOf, signed, whole } from "../lib/money";
import { transactionKind, transactionLabel } from "../lib/transactionLabel";
import { listState, PAGE_SIZES, pageOf, setPageSize } from "../ui/listState";
import { pagerHtml, pagerTopHtml, wirePager } from "../ui/pager";
import { emptyList, errorText, problem } from "../ui/parts";
import { sortButton, sortRows, wireSort, type SortKey } from "../ui/sort";

/* Transactions: the period on the left (all of it, a year or a month), and for
   it what came in, what went out and on what, then every transaction, each
   opening in place. */

/** "all", "y2026" or "m24323" (a month, see `monthOf`). */
type Period = string;

const KINDS: [string, string][] = [
  ["expense", "Expenses"],
  ["income", "Income"],
  ["transfer", "Transfers"],
  ["trade", "Trades"],
];
const NO_CATEGORY = "-";

/** Kept between visits, like a list's search and filters. */
const kept = { period: "all" as Period, search: "", kind: "", account: "", category: "", open: null as string | null, page: 0, sort: "" };

/** What each column orders by; newest first when none is chosen. */
const SORTS: Record<string, (t: FinanceTransaction) => SortKey> = {
  date: (t) => t.date,
  description: (t) => transactionLabel(t),
  category: (t) => t.category?.trim(),
  account: (t) => accountsText(t),
  amount: (t) => (t.type === "transfer" && netEffect(t) === 0 ? t.amountBase : netEffect(t)),
};

function inPeriod(t: FinanceTransaction, period: Period): boolean {
  if (period === "all") return true;
  if (period[0] === "y") return new Date(t.date).getFullYear() === Number(period.slice(1));
  return monthOf(t.date) === Number(period.slice(1));
}

function periodTitle(period: Period): string {
  if (period === "all") return "all time";
  if (period[0] === "y") return period.slice(1);
  return monthName(Number(period.slice(1)), "long", true);
}

const plain = (s: string): string => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** Every word of the search somewhere in what the row shows. */
function matches(t: FinanceTransaction, words: string[]): boolean {
  if (!words.length) return true;
  const text = plain([transactionLabel(t), t.note, t.category, purposeOf(t), t.accountName, t.toAccountName, cents(t.amountBase), transactionKind(t)].filter(Boolean).join(" "));
  return words.every((w) => text.includes(w));
}

function amountCell(t: FinanceTransaction, base: string): string {
  const n = netEffect(t);
  const foreign = t.currencyCode !== base ? `<small>${escapeHtml(cents(t.amount))} ${escapeHtml(t.currencyCode)}</small>` : "";
  const shown = t.type === "transfer" && n === 0 ? cents(t.amountBase) : signed(n, cents);
  return `<span class="money-amount money-${n > 0 ? "in" : n < 0 ? "out" : "move"}">${shown}${foreign}</span>`;
}

function accountsText(t: FinanceTransaction): string {
  if (t.type === "transfer" && t.toAccountName) return `${t.accountName ?? "?"} → ${t.toAccountName}`;
  return t.accountName ?? "";
}

/** What a row shows once opened: the bank's whole wording and the rest. */
function more(t: FinanceTransaction, base: string): string {
  const day = new Date(t.date).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  const facts = [
    day,
    accountsText(t),
    t.currencyCode !== base ? `${cents(t.amount)} ${t.currencyCode} at ${t.rateUsed} = ${cents(t.amountBase)} ${base}` : "",
    t.isDraft ? "A draft: not confirmed yet" : "",
  ].filter(Boolean);
  return `<tr class="money-more"><td colspan="6"><div>
    <span><span>${escapeHtml(t.note || transactionLabel(t))}</span><small>${facts.map(escapeHtml).join(" · ")}</small></span>
    ${t.receiptId ? `<a class="ui-button" href="${escapeHtml(formatAddress({ view: "receipts", item: t.receiptId }))}">Open receipt</a>` : ""}
  </div></td></tr>`;
}

export function mount(root: HTMLElement, item: string | null): () => void {
  let all: FinanceTransaction[] | null = null;
  let failure = "";
  let base = "EUR";
  let closed = false;
  // Opened by its address: the row is shown open, in its month.
  let reveal = item;

  const view = el(`
    <div class="money-page">
      <nav class="money-periods" aria-label="Period"><h1>Transactions</h1><div data-slot="periods"></div></nav>
      <div class="money-main ui-page">
        <div class="ui-filters">
          <input class="ui-field" type="search" placeholder="Search" aria-label="Search transactions" data-slot="search" />
          <select class="ui-field" data-filter="kind" aria-label="All types"></select>
          <select class="ui-field" data-filter="account" aria-label="All accounts"></select>
          <select class="ui-field" data-filter="category" aria-label="All categories"></select>
          <span class="ui-count" data-slot="count" aria-live="polite"></span>
          <div data-slot="pager-top"></div>
        </div>
        <div data-slot="problem"></div>
        <div data-slot="summary"></div>
        <table class="ui-table money-table">
          <thead><tr><th scope="col">${sortButton("date", "Date")}</th><th scope="col">${sortButton("description", "Description")}</th><th scope="col" class="ui-hide-medium">${sortButton("category", "Category")}</th><th scope="col" class="ui-hide-narrow">${sortButton("account", "Account")}</th><th scope="col"><span class="sr-only">Receipt</span></th><th scope="col" class="ui-number">${sortButton("amount", `<span data-slot="currency">EUR</span>`)}</th></tr></thead>
          <tbody></tbody>
        </table>
        <div data-slot="empty"></div>
        <div data-slot="more"></div>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
  const body = view.querySelector("tbody") as HTMLElement;
  const search = slot("search") as HTMLInputElement;
  search.value = kept.search;
  const select = (name: string): HTMLSelectElement => view.querySelector(`[data-filter='${name}']`) as HTMLSelectElement;

  const options = (name: string, all: string, list: [string, string][], value: string): void => {
    const s = select(name);
    s.innerHTML = [["", all], ...list].map(([v, w]) => `<option value="${escapeHtml(v)}">${escapeHtml(w)}</option>`).join("");
    s.value = list.some(([v]) => v === value) ? value : "";
  };

  const filtered = (): FinanceTransaction[] => {
    const words = plain(kept.search).split(/\s+/).filter(Boolean);
    return sortRows(
      (all ?? []).filter(
        (t) =>
          (!kept.kind || transactionKind(t) === kept.kind) &&
          (!kept.account || t.accountId === kept.account || t.toAccountId === kept.account) &&
          (!kept.category || (kept.category === NO_CATEGORY ? !t.category?.trim() : t.category === kept.category)) &&
          matches(t, words),
      ),
      kept.sort,
      (column) => SORTS[column],
    );
  };

  const periodsHtml = (found: FinanceTransaction[]): string => {
    const months = [...new Set((all ?? []).map((t) => monthOf(t.date)))].sort((a, b) => b - a);
    const net = (period: Period): string => signed(found.filter((t) => inPeriod(t, period)).reduce((s, t) => s + netEffect(t), 0));
    const entry = (period: Period, name: string, month: boolean): string =>
      `<button type="button" class="money-period${month ? " is-month" : ""}" data-period="${period}" aria-pressed="${period === kept.period}"><span>${escapeHtml(name)}</span><span>${net(period)}</span></button>`;
    let html = entry("all", "All time", false);
    let year = 0;
    for (const m of months) {
      const y = Math.floor(m / 12);
      if (y !== year) html += entry(`y${(year = y)}`, String(y), false);
      html += entry(`m${m}`, monthName(m), true);
    }
    return html;
  };

  const summaryHtml = (rows: FinanceTransaction[]): string => {
    const { in: came, out: went } = inOut(rows);
    const months = [...new Set(rows.map((t) => monthOf(t.date)))].sort((a, b) => a - b);
    const many = kept.period[0] !== "m" && months.length > 1;
    // The current month is not over, so it is left out of the usual one.
    const done = months.filter((m) => m !== monthOf(Date.now())).map((m) => inOut(rows.filter((t) => monthOf(t.date) === m)).out);
    const usual = many ? median(done) : null;
    const byMonth = months.map((m) => ({ m, ...inOut(rows.filter((t) => monthOf(t.date) === m)) }));
    const top = Math.max(1, ...byMonth.map((b) => Math.max(b.in, b.out)));
    const spent = parts(
      rows.filter((t) => netEffect(t) < 0).map((t) => [purposeOf(t), -netEffect(t)]),
      8,
    );
    const firstYear = byMonth.length ? Math.floor(byMonth[0].m / 12) : 0;
    const lastYear = byMonth.length ? Math.floor(byMonth[byMonth.length - 1].m / 12) : 0;
    return `
      <div class="money-figures">
        <div><small>Spent, ${escapeHtml(periodTitle(kept.period))}</small><p><strong>${whole(went)}</strong> <span class="ui-note">${escapeHtml(base)}</span></p></div>
        <div><small>Came in</small><b>${whole(came)}</b></div>
        <div><small>Difference</small><b>${signed(came - went)}</b></div>
        ${usual !== null ? `<div><small>Spent in a usual month</small><b>${whole(usual)}</b></div>` : ""}
      </div>
      ${
        many
          ? `<section class="money-section"><header><h2>Month by month</h2><div class="ui-key"><span><i style="background: var(--p-success)"></i>In</span><span><i style="background: var(--p-accent)"></i>Out</span></div></header>
              <div class="money-bars">${byMonth
                .map(
                  (b) =>
                    `<button type="button" data-period="m${b.m}" aria-label="${escapeHtml(`${monthName(b.m, "long", true)}: in ${whole(b.in)}, out ${whole(b.out)}`)}"><span><i style="height: ${((b.in / top) * 100).toFixed(1)}%" class="is-in"></i><i style="height: ${((b.out / top) * 100).toFixed(1)}%" class="is-out"></i></span>${escapeHtml(monthName(b.m, "short"))}${firstYear !== lastYear && b.m % 12 === 0 ? ` ${Math.floor(b.m / 12)}` : ""}</button>`,
                )
                .join("")}</div></section>`
          : ""
      }
      ${
        spent.length
          ? `<section class="money-section"><header><h2>Where it went</h2></header><div class="money-went">${spent
              .map(
                (p) =>
                  `<div><span>${escapeHtml(p.name)}</span><i style="width: ${Math.max(1, (p.value / spent[0].value) * 100).toFixed(1)}%"${p.others ? ` class="is-others"` : ""}></i><span class="ui-number">${whole(p.value)}</span><span class="ui-note ui-number">${Math.round((p.value / went) * 100)}%</span></div>`,
              )
              .join("")}</div></section>`
          : ""
      }`;
  };

  const rowHtml = (t: FinanceTransaction, date: string): string => {
    const open = kept.open === t.id;
    const label = transactionLabel(t);
    return `<tr data-id="${escapeHtml(t.id)}" class="ui-opens${open ? " is-open" : ""}">
      <td class="ui-note">${escapeHtml(date)}</td>
      <td><div class="money-cut"><button type="button" class="money-row" aria-expanded="${open}" title="${escapeHtml(t.note ?? label)}">${escapeHtml(label)}</button>${t.isDraft ? `<span class="ui-state-waiting">Draft</span>` : ""}</div></td>
      <td class="ui-note ui-hide-medium"><div class="money-cut">${escapeHtml(t.category ?? "")}</div></td>
      <td class="ui-note ui-hide-narrow"><div class="money-cut" title="${escapeHtml(accountsText(t))}">${escapeHtml(accountsText(t))}</div></td>
      <td class="ui-note">${t.receiptId ? "Receipt" : ""}</td>
      <td class="ui-number">${amountCell(t, base)}</td>
    </tr>${open ? more(t, base) : ""}`;
  };

  const render = (): void => {
    slot("problem").innerHTML = problem(failure);
    if (!all) return;
    const accounts = new Map<string, string>();
    for (const t of all) {
      if (t.accountId) accounts.set(t.accountId, t.accountName ?? "?");
      if (t.toAccountId) accounts.set(t.toAccountId, t.toAccountName ?? "?");
    }
    const categories = [...new Set(all.map((t) => t.category?.trim()).filter((c): c is string => !!c))].sort((a, b) => a.localeCompare(b));
    options("kind", "All types", KINDS, kept.kind);
    options("account", "All accounts", [...accounts].sort((a, b) => a[1].localeCompare(b[1])), kept.account);
    options("category", "All categories", [...categories.map((c): [string, string] => [c, c]), [NO_CATEGORY, "No category"]], kept.category);
    if (kept.period !== "all" && !all.some((t) => inPeriod(t, kept.period))) kept.period = "all";

    const found = filtered();
    const rows = found.filter((t) => inPeriod(t, kept.period));
    const inAll = all.filter((t) => inPeriod(t, kept.period)).length;
    slot("periods").innerHTML = periodsHtml(found);
    slot("count").textContent = rows.length === inAll ? `${rows.length.toLocaleString()} transactions` : `${rows.length.toLocaleString()} of ${inAll.toLocaleString()}`;
    slot("currency").textContent = base;
    slot("summary").innerHTML = rows.length ? summaryHtml(rows) : "";

    const byMonth = kept.period[0] === "m";
    let before = "";
    const size = listState("transactions").size;
    const paging = pageOf(rows, kept.page, size);
    kept.page = paging.page;
    pages = paging.pages;
    body.innerHTML = paging.shown
      .map((t) => {
        const d = new Date(t.date);
        const day = byMonth ? d.toLocaleDateString(undefined, { weekday: "short", day: "numeric" }) : d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
        // A day said once while the rows go by date; out of that order every row says it.
        const byDate = !kept.sort || kept.sort.startsWith("date:");
        const shown = byDate && day === before ? "" : day;
        before = day;
        return rowHtml(t, shown);
      })
      .join("");
    (view.querySelector("table") as HTMLElement).hidden = rows.length === 0;
    slot("empty").innerHTML = rows.length
      ? ""
      : all.length
        ? emptyList("Nothing matches", "Change the search or the filters, or choose another period.")
        : emptyList("No transactions yet", "They come from the statements you import on the Statements page.");
    slot("more").innerHTML = pagerHtml(paging.page, paging.pages, rows.length, size, PAGE_SIZES);
    slot("pager-top").innerHTML = pagerTopHtml(paging.page, paging.pages);
  };

  let pages = 1;
  const look = (): void => {
    kept.page = 0;
    render();
  };
  const unwire = wirePager(view, {
    pages: () => pages,
    turn: (to, below) => {
      kept.page = to;
      render();
      if (below) view.querySelector("table")?.scrollIntoView({ block: "start" });
    },
    resize: (size) => {
      setPageSize("transactions", size);
      look();
    },
  });
  search.addEventListener("input", () => {
    kept.search = search.value;
    look();
  });
  wireSort(
    view.querySelector("thead") as HTMLElement,
    () => kept.sort,
    (sort) => {
      kept.sort = sort;
      look();
    },
  );
  view.addEventListener("change", (event) => {
    const s = (event.target as HTMLElement).closest<HTMLSelectElement>("[data-filter]");
    if (!s) return;
    kept[s.dataset.filter as "kind" | "account" | "category"] = s.value;
    look();
  });
  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    if (target.closest("a, [data-sort]")) return;
    const period = target.closest<HTMLElement>("[data-period]")?.dataset.period;
    if (period) {
      kept.period = period;
      kept.open = null;
      look();
      view.querySelector(".money-main")?.scrollIntoView({ block: "start" });
      return;
    }
    const row = target.closest<HTMLElement>("tr.ui-opens");
    if (row && !window.getSelection()?.toString()) {
      kept.open = kept.open === row.dataset.id ? null : (row.dataset.id ?? null);
      render();
      body.querySelector<HTMLElement>(`tr[data-id='${CSS.escape(row.dataset.id ?? "")}'] .money-row`)?.focus();
    }
  });

  const load = async (): Promise<void> => {
    try {
      const [res, currency] = await Promise.all([api.listTransactions(), api.getBaseCurrency().catch(() => null)]);
      const fail = isEnvelopeFailure(res);
      if (fail) throw new Error(fail);
      all = (unwrapList(res) as FinanceTransaction[]).sort((a, b) => b.date - a.date);
      if (currency?.success && currency.data) base = currency.data;
      failure = "";
    } catch (e) {
      failure = `Could not load the transactions: ${errorText(e)}`;
    }
    if (closed) return;
    const shown = reveal && all?.find((t) => t.id === reveal);
    if (shown) {
      // Its month, with nothing filtering it out.
      Object.assign(kept, { period: `m${monthOf(shown.date)}`, search: "", kind: "", account: "", category: "", open: shown.id });
      search.value = "";
      // The page it is on.
      const month = filtered().filter((t) => inPeriod(t, kept.period));
      kept.page = Math.max(0, Math.floor(month.findIndex((t) => t.id === shown.id) / listState("transactions").size));
    }
    render();
    if (shown) body.querySelector(`tr[data-id='${CSS.escape(shown.id)}']`)?.scrollIntoView({ block: "center" });
    reveal = null;
  };

  render();
  void load();
  return () => {
    closed = true;
    unwire();
  };
}
