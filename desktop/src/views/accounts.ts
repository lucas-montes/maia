import { formatAddress } from "../lib/address";
import {
  api,
  isEnvelopeFailure,
  unwrapList,
  type FinanceAccount,
  type FinanceAccountRoot,
  type FinanceTransaction,
  type Position,
  type StatementSummary,
} from "../lib/api";
import { rootsForLeaf } from "../lib/accountTree";
import { el, escapeHtml } from "../lib/dom";
import { guardForm } from "../lib/leave";
import { balanceSeries, cents, effect, flow, signed, whole } from "../lib/money";
import { held as heldOf, moneyText } from "../lib/instruments";
import { heldAtCost, positionCells } from "../lib/positions";
import { blocks, flowChart, splitBar } from "../ui/breakdown";
import { datedLine, type DrawnChart } from "../ui/chart";
import { parseNumber } from "../ui/form";
import { mountItemPage } from "../ui/itemPage";
import { listState } from "../ui/listState";
import { button, emptyList, errorText, facts, problem } from "../ui/parts";
import { sortButton, sortTables, wireTableSorts } from "../ui/sort";

/* Accounts: all of them by what the money is for (to spend, put away,
   invested), then the institutions they belong to. An account opens as its
   own page, which for securities shows the holdings. */

const SOURCE_LABELS: Record<string, string> = {
  credit_agricole: "Crédit Agricole",
  trading212: "Trading 212",
  firstrade: "Firstrade",
};

/** What an account holds. The server owns this vocabulary and ignores any
 *  other type in a push; an account keeps showing a type outside it. */
const ACCOUNT_TYPES = ["cash", "savings", "securities"];
const KINDS = ["bank", "broker", "neobank"];

type Group = "cash" | "savings" | "securities";
const GROUPS: { group: Group; title: string; words: string; color: string }[] = [
  { group: "cash", title: "Cash", words: "Ready to spend", color: "var(--p-data-1)" },
  { group: "savings", title: "Savings", words: "Put away", color: "var(--p-data-2)" },
  { group: "securities", title: "Securities", words: "Invested, at what you paid", color: "var(--p-data-3)" },
];

function groupOf(a: Pick<FinanceAccount, "type">): Group {
  return a.type === "savings" || a.type === "securities" ? a.type : "cash";
}

const capital = (s: string): string => s.charAt(0).toUpperCase() + s.slice(1);
const YEAR = 365 * 864e5;

interface Money {
  accounts: FinanceAccount[];
  roots: FinanceAccountRoot[];
  transactions: FinanceTransaction[];
  positions: Position[];
  statements: StatementSummary[];
  base: string;
}

/** Everything both pages show. Only the accounts must load; without the rest
 *  the page shows less, not nothing. */
async function loadMoney(): Promise<Money> {
  const [accounts, roots, transactions, positions, statements, base] = await Promise.allSettled([
    api.listAccounts(),
    api.listAccountRoots(),
    api.listTransactions(),
    api.listPositions(),
    api.listStatements({}),
    api.getBaseCurrency(),
  ] as const);
  if (accounts.status === "rejected") throw accounts.reason;
  const fail = isEnvelopeFailure(accounts.value);
  if (fail) throw new Error(fail);
  const ok = <T,>(r: PromiseSettledResult<unknown>): T[] => (r.status === "fulfilled" && !isEnvelopeFailure(r.value) ? (unwrapList(r.value) as T[]) : []);
  return {
    accounts: ok<FinanceAccount>(accounts),
    roots: ok<FinanceAccountRoot>(roots),
    transactions: ok<FinanceTransaction>(transactions).sort((a, b) => b.date - a.date),
    positions: positions.status === "fulfilled" && positions.value.success ? (positions.value.data ?? []) : [],
    statements: statements.status === "fulfilled" ? ((statements.value as { data?: { items?: StatementSummary[] } }).data?.items ?? []) : [],
    base: base.status === "fulfilled" && base.value.success && base.value.data ? base.value.data : "EUR",
  };
}

const balanceOf = (accounts: FinanceAccount[]): number => accounts.reduce((s, a) => s + (Number.isFinite(a.balance) ? a.balance : 0), 0);
const money = (n: number): string => (Number.isFinite(n) ? `${n < 0 ? "−" : ""}${cents(n)}` : "—");

/** The holdings as blocks, at what they cost; those of unknown cost are said, not drawn. */
function holdingsBlocks(positions: Position[], big: boolean): string {
  const held = positions.filter((p) => p.quantity !== 0);
  const bySymbol = new Map<string, number>();
  for (const p of held) if (p.costBasis !== null && p.quantity > 0) bySymbol.set(p.symbol, (bySymbol.get(p.symbol) ?? 0) + p.costBasis);
  // More sold than bought means the statements began after the first purchase.
  const unknown = held.filter((p) => p.costBasis === null || p.quantity < 0).length;
  const drawn = blocks(
    [...bySymbol].map(([name, value]) => ({ name, value, detail: big ? `${whole(value)} paid` : undefined })),
    "What the holdings cost, by share",
  );
  const note = unknown ? `<p class="ui-note">${unknown} holding${unknown === 1 ? " is" : "s are"} not drawn: what ${unknown === 1 ? "it" : "they"} cost is unknown until you add what was held before the first statement.</p>` : "";
  return drawn || note ? `<div class="money-blocks${big ? " is-big" : ""}">${drawn}${note}</div>` : "";
}

// ---- The list ----

function mountList(root: HTMLElement): () => void {
  let data: Money | null = null;
  let failure = "";
  let closed = false;
  const charts: DrawnChart[] = [];
  /** The institution being renamed, "new" for a new one, or null. */
  let editing: string | null = null;
  let release: (() => void) | null = null;

  const view = el(`<div class="ui-page money-accounts"></div>`);
  root.replaceChildren(view);

  const institutionName = (a: FinanceAccount): string => data?.roots.find((r) => r.id === a.rootId)?.name ?? "No institution";

  const stripHtml = (d: Money, g: (typeof GROUPS)[number], accounts: FinanceAccount[]): string => {
    const now = Date.now();
    const series = balanceSeries(d.transactions, accounts, now - YEAR, now, 2);
    let visual = "";
    if (g.group === "cash") {
      const f = flow(d.transactions, accounts.map((a) => a.id), now - YEAR, now, 6);
      visual = f.cameTotal || f.wentTotal
        ? `<div class="money-came"><p><strong>Came from</strong> <span class="ui-note">${whole(f.cameTotal)} in 12 months</span></p>${splitBar(f.came)}</div>
           <div class="money-came"><p><strong>Went to</strong> <span class="ui-note">${whole(f.wentTotal)} in 12 months</span></p>${splitBar(f.went)}</div>`
        : `<p class="ui-note">Nothing came in or went out in 12 months.</p>`;
    } else if (g.group === "securities") {
      const ids = new Set(accounts.map((a) => a.id));
      visual = holdingsBlocks(d.positions.filter((p) => ids.has(p.accountId)), false) || `<p class="ui-note">No holdings yet.</p>`;
    } else {
      visual = `<div class="ui-chart money-line"><canvas data-group="${g.group}" role="img" aria-label="${escapeHtml(g.title)} over the last 12 months"></canvas></div>`;
    }
    return `
      <section class="money-strip" aria-label="${escapeHtml(g.title)}">
        <div class="money-strip-figure">
          <h2><i style="background: ${g.color}"></i>${escapeHtml(g.title)}</h2>
          <strong>${whole(balanceOf(accounts))}</strong>
          <small>${escapeHtml(g.words)}</small>
          <small>${signed(series[2].value - series[0].value)} in 12 months</small>
        </div>
        <div class="money-strip-visual">${visual}</div>
        <div class="money-strip-accounts">${accounts
          .map(
            (a) =>
              `<a href="${escapeHtml(formatAddress({ view: "accounts", item: a.id }))}"><span><span>${escapeHtml(a.name)}</span><small>${escapeHtml(institutionName(a))}</small></span><span class="ui-number">${money(a.balance)}</span></a>`,
          )
          .join("")}</div>
      </section>`;
  };

  const institutionsHtml = (d: Money): string => {
    const row = (r: FinanceAccountRoot): string => {
      const leaves = d.accounts.filter((a) => a.rootId === r.id);
      if (editing === r.id) {
        return `<tr class="ui-editing" data-root="${escapeHtml(r.id)}"><td><input class="ui-field" name="name" aria-label="Name" value="${escapeHtml(r.name)}" /></td><td>${escapeHtml(capital(r.kind))}</td><td class="ui-number">${leaves.length}</td><td class="ui-number">${money(balanceOf(leaves))}</td><td class="ui-row-actions"><div>${button({ label: "Cancel", action: "cancel" })}${button({ label: "Save", kind: "main", action: "save" })}</div></td></tr><tr class="ui-editing-errors"><td colspan="5" data-slot="error"></td></tr>`;
      }
      return `<tr data-root="${escapeHtml(r.id)}"><td>${escapeHtml(r.name)}</td><td class="ui-note">${escapeHtml(capital(r.kind))}${r.source ? ` · ${escapeHtml(SOURCE_LABELS[r.source] ?? r.source)}` : ""}</td><td class="ui-number">${leaves.length}</td><td class="ui-number" data-v="${balanceOf(leaves)}">${money(balanceOf(leaves))}</td><td class="ui-row-actions"><div>${button({ label: "Rename", action: "rename" })}</div></td></tr>`;
    };
    const fresh =
      editing === "new"
        ? `<tr class="ui-editing" data-root="new"><td><input class="ui-field" name="name" aria-label="Name" placeholder="Name" /></td><td><select class="ui-field" name="kind" aria-label="Kind">${KINDS.map((k) => `<option value="${k}"${k === "neobank" ? " selected" : ""}>${capital(k)}</option>`).join("")}</select></td><td></td><td></td><td class="ui-row-actions"><div>${button({ label: "Cancel", action: "cancel" })}${button({ label: "Save", kind: "main", action: "save" })}</div></td></tr><tr class="ui-editing-errors"><td colspan="5" data-slot="error"></td></tr>`
        : "";
    const loose = d.accounts.filter((a) => !a.rootId || !d.roots.some((r) => r.id === a.rootId));
    return `
      <section class="money-section" aria-label="Institutions">
        <header><h2>Institutions</h2></header>
        <table class="ui-table" data-sorts="institutions">
          <thead><tr><th scope="col">${sortButton("0", "Name")}</th><th scope="col">${sortButton("1", "Kind")}</th><th scope="col" class="ui-number">${sortButton("2", "Accounts")}</th><th scope="col" class="ui-number">${sortButton("3", `Total, ${escapeHtml(d.base)}`)}</th><th class="ui-row-actions"><span class="sr-only">Actions</span></th></tr></thead>
          <tbody>${fresh}${d.roots.map(row).join("")}</tbody>
        </table>
        ${loose.length ? `<p class="ui-note">Not under an institution: ${loose.map((a) => escapeHtml(a.name)).join(", ")}. Edit an account to file it under one.</p>` : ""}
        <p class="ui-note">An institution you make has no provider of its own, so it holds the accounts an import did not create.</p>
      </section>`;
  };

  const render = (): void => {
    charts.splice(0).forEach((c) => c.destroy());
    const d = data;
    const head = `<header class="ui-head"><h1>Accounts</h1>${button({ label: "New institution", kind: "main", action: "new" })}</header>${problem(failure)}`;
    if (!d) {
      view.innerHTML = head;
      return;
    }
    if (!d.accounts.length && !d.roots.length) {
      view.innerHTML = head + emptyList("No accounts yet", "Import a statement on the Statements page, and its accounts show up here with their balance.");
      return;
    }
    const now = Date.now();
    const total = balanceOf(d.accounts);
    const year = balanceSeries(d.transactions, d.accounts, now - YEAR, now, 2);
    const grouped = GROUPS.map((g) => ({ g, accounts: d.accounts.filter((a) => groupOf(a) === g.group) })).filter((x) => x.accounts.length);
    listState("accounts").order = grouped.flatMap((x) => x.accounts.map((a) => a.id));
    view.innerHTML = `${head}
      <div class="money-figures">
        <div><small>All accounts</small><p><strong>${whole(total)}</strong> <span class="ui-note">${escapeHtml(d.base)}</span></p></div>
        <div><small>In 12 months</small><b>${signed(year[2].value - year[0].value)}</b></div>
        ${d.accounts.some((a) => groupOf(a) === "securities") ? `<small class="money-aside">Securities count at what you paid for them</small>` : ""}
      </div>
      <div class="ui-split" aria-hidden="true">${grouped.map(({ g, accounts }) => `<i style="flex: ${Math.max(balanceOf(accounts), 0)} 1 0.25rem; background: ${g.color}"></i>`).join("")}</div>
      ${grouped.map(({ g, accounts }) => stripHtml(d, g, accounts)).join("")}
      ${institutionsHtml(d)}`;
    sortTables(view);
    for (const canvas of view.querySelectorAll<HTMLCanvasElement>("canvas[data-group]")) {
      const accounts = d.accounts.filter((a) => groupOf(a) === canvas.dataset.group);
      const points = balanceSeries(d.transactions, accounts, now - YEAR, now, 90);
      charts.push(datedLine(canvas, { points: points.map((p) => ({ ...p, words: `${cents(p.value)} ${d.base}` })), from: now - YEAR, to: now, format: (v) => whole(v), dots: false, fill: true }));
    }
    view.querySelector<HTMLInputElement>(".ui-editing .ui-field")?.focus();
  };

  const stopEditing = (): void => {
    release?.();
    release = null;
    editing = null;
  };

  const startEditing = (id: string): void => {
    stopEditing();
    editing = id;
    render();
    const line = view.querySelector<HTMLElement>(".ui-editing");
    const before = line ? [...line.querySelectorAll<HTMLInputElement>(".ui-field")].map((f) => f.value).join("\n") : "";
    release = guardForm(() => (line ? [...line.querySelectorAll<HTMLInputElement>(".ui-field")].map((f) => f.value).join("\n") !== before : false));
  };

  const save = async (): Promise<void> => {
    const line = view.querySelector<HTMLElement>(".ui-editing");
    const error = view.querySelector<HTMLElement>("[data-slot='error']");
    if (!line || !error || !editing) return;
    const name = line.querySelector<HTMLInputElement>("[name='name']")?.value.trim() ?? "";
    if (!name) {
      error.textContent = "Name: fill this in";
      return;
    }
    const saveButton = line.querySelector<HTMLButtonElement>("[data-action='save']");
    if (saveButton) saveButton.disabled = true;
    try {
      const res =
        editing === "new"
          ? await api.createAccountRoot({ name, kind: line.querySelector<HTMLSelectElement>("[name='kind']")?.value ?? "neobank" })
          : await api.renameAccountRoot({ id: editing, name });
      if (!res.success) throw new Error(res.error ?? "no answer");
      stopEditing();
      await load();
    } catch (e) {
      if (saveButton) saveButton.disabled = false;
      error.textContent = `Not saved: ${errorText(e)}`;
    }
  };

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const action = target.closest<HTMLElement>("[data-action]")?.dataset.action;
    const rootId = target.closest<HTMLElement>("tr[data-root]")?.dataset.root;
    if (action === "new") startEditing("new");
    else if (action === "rename" && rootId) startEditing(rootId);
    else if (action === "cancel") {
      stopEditing();
      render();
    } else if (action === "save") void save();
  });
  view.addEventListener("keydown", (event) => {
    if (!(event.target as HTMLElement).closest(".ui-editing")) return;
    if (event.key === "Enter") {
      event.preventDefault();
      void save();
    } else if (event.key === "Escape") {
      event.preventDefault();
      stopEditing();
      render();
    }
  });

  const load = async (): Promise<void> => {
    try {
      data = await loadMoney();
      failure = "";
    } catch (e) {
      failure = `Could not load the accounts: ${errorText(e)}`;
    }
    if (!closed) render();
  };

  const unsort = wireTableSorts(view);
  render();
  void load();
  return () => {
    closed = true;
    unsort();
    stopEditing();
    charts.forEach((c) => c.destroy());
  };
}

// ---- One account ----

interface Loaded {
  account: FinanceAccount;
  money: Money;
}

const FLOW_PERIODS: [string, (now: Date) => number][] = [
  ["12 months", (now) => now.getTime() - YEAR],
  ["3 months", (now) => new Date(now.getFullYear(), now.getMonth() - 3, now.getDate()).getTime()],
  ["This month", (now) => new Date(now.getFullYear(), now.getMonth(), 1).getTime()],
];

function aboutHtml({ account: a, money: m }: Loaded): string {
  const institution = m.roots.find((r) => r.id === a.rootId);
  const statements = m.statements.filter((s) => s.accountId === a.id);
  return `
    <section class="money-about" aria-label="About this account">
      ${facts([
        ["Institution", institution?.name ?? "None"],
        ["Holds", capital(a.type)],
        ["Statements from", a.source ? (SOURCE_LABELS[a.source] ?? a.source) : null],
        ["Number", a.externalId],
        ["Opened with", `${money(a.openingBalance)} ${m.base}`],
        ["Note", a.note],
        ["Added to Maia", new Date(a.createdAt).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" })],
      ])}
      <div>
        <h2>Statements</h2>
        ${
          statements.length
            ? `<div class="money-links">${statements
                .map(
                  (s) =>
                    `<a href="#/statements"><span>${escapeHtml(s.periodStart && s.periodEnd ? `${s.periodStart} to ${s.periodEnd}` : s.accountName)}</span><span class="ui-note">${s.importedCount} imported${s.pendingCount ? `, ${s.pendingCount} waiting` : ""}</span></a>`,
                )
                .join("")}</div>`
            : `<p class="ui-note">None yet.</p>`
        }
      </div>
    </section>`;
}

function ledgerHtml({ account: a, money: m }: Loaded, trades: boolean): string {
  const own = m.transactions.filter((t) => t.accountId === a.id || t.toAccountId === a.id);
  if (!own.length) return emptyList("No transactions yet", "They come from the statements you import.");
  let balance = a.balance;
  const rows = own.map((t) => {
    const e = effect(t, a.id);
    const after = balance;
    balance -= e;
    const other = t.type === "transfer" ? (t.accountId === a.id ? t.toAccountName : t.accountName) : null;
    const label = t.trade ? `${t.trade.side === "buy" ? "Bought" : "Sold"} ${t.trade.quantity ?? ""} ${t.trade.symbol}${t.trade.price !== null ? ` at ${t.trade.price}` : ""}` : t.note || t.category || capital(t.type);
    return `<tr><td class="ui-note" data-v="${t.date}">${escapeHtml(new Date(t.date).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" }))}</td>
      <td><a href="${escapeHtml(formatAddress({ view: "transactions", item: t.id }))}">${escapeHtml(label)}</a>${other && !t.trade ? `<small class="ui-note"> ${t.accountId === a.id ? "to" : "from"} ${escapeHtml(other)}</small>` : ""}</td>
      <td class="ui-note ui-hide-medium">${escapeHtml(t.category ?? "")}</td>
      <td class="ui-number" data-v="${e}"><span class="money-amount money-${e > 0 ? "in" : e < 0 ? "out" : "move"}">${signed(e, cents)}</span></td>
      ${trades ? "" : `<td class="ui-number ui-note" data-v="${after}">${money(after)}</td>`}</tr>`;
  });
  return `<div class="money-scroll"><table class="ui-table" data-sorts="ledger"><thead><tr><th scope="col">${sortButton("0", "Date")}</th><th scope="col">${sortButton("1", trades ? "Trade" : "Description")}</th><th scope="col" class="ui-hide-medium">${sortButton("2", "Category")}</th><th scope="col" class="ui-number">${sortButton("3", escapeHtml(m.base))}</th>${trades ? "" : `<th scope="col" class="ui-number">${sortButton("4", "Balance")}</th>`}</tr></thead><tbody>${rows.join("")}</tbody></table></div>`;
}

function holdingsHtml({ account: a, money: m }: Loaded, opening: string | null): string {
  const held = m.positions.filter((p) => p.accountId === a.id);
  const total = [...heldAtCost(held).values()].reduce<number | null>((s, v) => (s === null || v === null ? null : s + v), 0);
  const rows = held
    .map((p) => {
      const c = positionCells(p);
      const part = total && p.costBasis !== null && p.quantity > 0 ? `${Math.round((p.costBasis / total) * 100)}%` : "";
      const income = moneyText(heldOf([p]).income);
      const symbol = escapeHtml(p.symbol || "no ticker");
      const name = p.name ? `<small class="ui-note money-holding-name">${escapeHtml(p.name)}</small>` : "";
      const instrument = p.instrumentId ? `<a class="money-holding" href="${formatAddress({ view: "instruments", item: p.instrumentId })}"><b>${symbol}</b>${name}</a>` : `<span class="money-holding"><b>${symbol}</b>${name}</span>`;
      return `<tr data-symbol="${escapeHtml(p.symbol)}"><td data-v="${escapeHtml(p.symbol)}">${instrument}</td><td class="ui-number" data-v="${part ? (p.costBasis ?? "") : ""}">${part}</td><td class="ui-number" data-v="${p.quantity}">${escapeHtml(c.shares)}</td><td class="ui-number ui-hide-medium" data-v="${p.quantity === 0 ? "" : (p.averagePrice ?? "")}">${escapeHtml(c.averagePrice)}</td><td class="ui-number${c.needsOpening ? " ui-state-waiting" : ""}" data-v="${p.quantity === 0 ? "" : (p.costBasis ?? "")}">${escapeHtml(c.cost)}</td><td class="ui-number ui-note ui-hide-narrow" data-v="${p.realisedGain ?? ""}">${escapeHtml(c.realisedGain)}</td><td class="ui-number ui-hide-narrow" data-v="${p.income.reduce((s, m) => s + m.amount, 0) || ""}">${income === "–" ? `<span class="ui-note">–</span>` : escapeHtml(income)}</td>
        <td class="ui-row-actions"><div>${button({ label: p.opening || c.needsOpening ? "Opening" : "Add opening", action: "opening" })}${p.opening ? button({ label: "Clear", action: "clear-opening" }) : ""}</div></td></tr>`;
    })
    .join("");
  const current = held.find((p) => p.symbol === opening)?.opening ?? null;
  const form =
    opening === null
      ? button({ label: "Add what was held before the first statement", action: "opening" })
      : `<form class="money-opening" novalidate>
          <label class="ui-labelled">Symbol<input class="ui-field" name="symbol" value="${escapeHtml(opening)}" placeholder="VWCE" autocomplete="off" /></label>
          <label class="ui-labelled">Shares held<input class="ui-field ui-field-number" name="quantity" inputmode="decimal" value="${current ? escapeHtml(String(current.quantity)) : ""}" /></label>
          <label class="ui-labelled">What they cost in all, ${escapeHtml(held[0]?.currencyCode ?? m.base)}<input class="ui-field ui-field-number" name="cost" inputmode="decimal" value="${current ? escapeHtml(String(current.costBasis)) : ""}" /></label>
          <label class="ui-labelled">Held at the end of<input class="ui-field" type="date" name="asOf" value="${current ? new Date(current.asOf).toISOString().slice(0, 10) : ""}" /></label>
          <div class="ui-actions">${button({ label: "Cancel", action: "opening-cancel" })}${button({ label: "Save", kind: "main", submit: true })}</div>
          <p class="ui-note">What the account held before the trades the statements show. Trades after this day count on top of it; those on or before it are already in it.</p>
          <p class="ui-error" data-slot="opening-error"></p>
        </form>`;
  return `
    ${holdingsBlocks(held, true)}
    ${held.length ? `<div class="money-scroll"><table class="ui-table" data-sorts="holdings"><thead><tr><th scope="col">${sortButton("0", "Instrument")}</th><th scope="col" class="ui-number">${sortButton("1", "Part")}</th><th scope="col" class="ui-number">${sortButton("2", "Shares")}</th><th scope="col" class="ui-number ui-hide-medium">${sortButton("3", "Average price")}</th><th scope="col" class="ui-number">${sortButton("4", "Paid")}</th><th scope="col" class="ui-number ui-hide-narrow">${sortButton("5", "Gain from sales")}</th><th scope="col" class="ui-number ui-hide-narrow">${sortButton("6", "Income")}</th><th class="ui-row-actions"><span class="sr-only">Actions</span></th></tr></thead><tbody>${rows}</tbody></table></div>` : `<p class="ui-note">No trades booked into this account yet.</p>`}
    <div>${form}</div>`;
}

function detailsHtml(l: Loaded): string {
  const { account: a, money: m } = l;
  const now = Date.now();
  const year = balanceSeries(m.transactions, [a], now - YEAR, now, 2);
  if (groupOf(a) === "securities") {
    const held = m.positions.filter((p) => p.accountId === a.id);
    const unknown = held.some((p) => p.quantity > 0 && p.costBasis === null);
    return `<div class="money-account">${aboutHtml(l)}
      <section class="money-rest" aria-label="Holdings">
        <div class="money-figures">
          <div><small>Paid in, less what sales brought back</small><p><strong>${money(a.balance)}</strong> <span class="ui-note">${escapeHtml(m.base)}</span></p>${unknown ? `<small>Some holdings are missing their cost</small>` : ""}</div>
          <div><small>Put in over 12 months</small><b>${signed(year[2].value - year[0].value)}</b></div>
        </div>
        <section class="money-section"><header><h2>What it is made of</h2></header><div data-slot="holdings">${holdingsHtml(l, null)}</div></section>
        <section class="money-section"><header><h2>Paid in, last 12 months</h2></header><div class="ui-chart money-line"><canvas role="img" aria-label="What was paid for the holdings over the last 12 months"></canvas></div></section>
        <section class="money-section"><header><h2>Trades and transfers</h2></header>${ledgerHtml(l, true)}</section>
      </section></div>`;
  }
  const month = new Date(new Date().getFullYear(), new Date().getMonth(), 1).getTime();
  const thisMonth = m.transactions.filter((t) => t.date >= month).map((t) => effect(t, a.id));
  return `<div class="money-account">${aboutHtml(l)}
    <section class="money-rest" aria-label="Money">
      <div class="money-figures">
        <div><small>Balance</small><p><strong>${money(a.balance)}</strong> <span class="ui-note">${escapeHtml(m.base)}</span></p></div>
        <div><small>In, this month</small><b>${whole(thisMonth.filter((n) => n > 0).reduce((s, n) => s + n, 0))}</b></div>
        <div><small>Out, this month</small><b>${whole(-thisMonth.filter((n) => n < 0).reduce((s, n) => s + n, 0))}</b></div>
      </div>
      <section class="money-section"><header><h2>Where it comes from, and where it goes</h2><div class="money-switch" role="group" aria-label="Period">${FLOW_PERIODS.map(([name], i) => `<button type="button" data-flow="${i}" aria-pressed="${i === 0}">${name}</button>`).join("")}</div></header><div data-slot="flow"></div></section>
      <section class="money-section"><header><h2>Balance, last 12 months</h2></header><div class="ui-chart money-line"><canvas role="img" aria-label="Balance over the last 12 months"></canvas></div></section>
      <section class="money-section"><header><h2>Transactions</h2></header>${ledgerHtml(l, false)}</section>
    </section></div>`;
}

function flowHtml({ account: a, money: m }: Loaded, period: number): string {
  const now = new Date();
  const f = flow(m.transactions, [a.id], FLOW_PERIODS[period][1](now), now.getTime(), 9);
  return flowChart(f, `Where the money in ${a.name} came from and where it went, ${FLOW_PERIODS[period][0].toLowerCase()}`) || `<p class="ui-note">Nothing came in or went out in this period.</p>`;
}

/** Saves an edit: the account, then its number and its institution, each
 *  through its own endpoint and only when it changed. */
async function saveAccount(a: FinanceAccount, values: Record<string, string | number | null>): Promise<void> {
  const source = String(values.source ?? "");
  const externalId = String(values.externalId ?? "");
  // Half an identity matches nothing.
  if ((source === "") !== (externalId === "")) throw new Error("statements from a provider need its account number, and a number needs its provider: set both, or clear both");
  const saved = await api.saveAccount({ id: a.id, name: String(values.name), accountType: String(values.type), currentBalance: Number(values.balance), note: String(values.note ?? "") });
  if (!saved.success) throw new Error(saved.error ?? "no answer");
  if (source !== (a.source ?? "") || externalId !== (a.externalId ?? "")) {
    const identity = await api.setAccountIdentity({ id: a.id, source, externalId });
    if (!identity.success) throw new Error(`the account is saved, but not its number: ${identity.error ?? "no answer"}`);
  }
  const rootId = String(values.root ?? "");
  if (rootId !== (a.rootId ?? "")) {
    const moved = await api.moveAccountToRoot({ id: a.id, rootId });
    if (!moved.success) throw new Error(`the account is saved, but not moved: ${moved.error ?? "no answer"}`);
  }
}

function mountAccount(root: HTMLElement, id: string): () => void {
  return mountItemPage<Loaded>(root, id, {
    view: "accounts",
    list: "Accounts",
    noun: "account",
    load: async (accountId) => {
      const m = await loadMoney();
      const account = m.accounts.find((a) => a.id === accountId);
      return account ? { account, money: m } : null;
    },
    title: (l) => l.account.name,
    details: detailsHtml,
    onDetails: (element, l) => {
      const { account: a, money: m } = l;
      const now = Date.now();
      const canvas = element.querySelector("canvas");
      const chart =
        canvas &&
        datedLine(canvas, {
          points: balanceSeries(m.transactions, [a], now - YEAR, now, 120).map((p) => ({ ...p, words: `${cents(p.value)} ${m.base}` })),
          from: now - YEAR,
          to: now,
          format: (v) => whole(v),
          dots: false,
          fill: true,
        });
      const flowSlot = element.querySelector<HTMLElement>("[data-slot='flow']");
      if (flowSlot) flowSlot.innerHTML = flowHtml(l, 0);
      const holdings = element.querySelector<HTMLElement>("[data-slot='holdings']");
      let openingRelease: (() => void) | null = null;

      const showHoldings = (opening: string | null): void => {
        if (!holdings) return;
        openingRelease?.();
        openingRelease = null;
        holdings.innerHTML = holdingsHtml(l, opening);
        sortTables(holdings);
        const form = holdings.querySelector("form");
        if (!form) return;
        form.querySelector<HTMLInputElement>(opening ? "[name='quantity']" : "[name='symbol']")?.focus();
        const values = (): string => [...form.querySelectorAll<HTMLInputElement>("input")].map((i) => i.value).join("\n");
        const before = values();
        openingRelease = guardForm(() => values() !== before);
        form.addEventListener("submit", async (event) => {
          event.preventDefault();
          const field = (name: string): string => form.querySelector<HTMLInputElement>(`[name='${name}']`)?.value.trim() ?? "";
          const error = form.querySelector<HTMLElement>("[data-slot='opening-error']")!;
          const symbol = field("symbol").toUpperCase();
          const quantity = parseNumber(field("quantity"));
          const costBasis = parseNumber(field("cost"));
          const day = field("asOf");
          if (!symbol || quantity === null || quantity <= 0 || costBasis === null || costBasis < 0 || !day) {
            error.textContent = "An opening needs the symbol, the shares held, what they cost and the day.";
            return;
          }
          const [y, mo, d] = day.split("-").map(Number);
          const res = await api.setOpeningPosition({ accountId: a.id, symbol, quantity, costBasis, asOf: Date.UTC(y, mo - 1, d) });
          if (!res.success) {
            error.textContent = `Not saved: ${res.error ?? "no answer"}`;
            return;
          }
          await reloadPositions();
          showHoldings(null);
        });
      };

      const reloadPositions = async (): Promise<void> => {
        const res = await api.listPositions();
        if (res.success && res.data) m.positions = res.data;
      };

      element.addEventListener("click", async (event) => {
        const target = event.target as HTMLElement;
        const period = target.closest<HTMLElement>("[data-flow]");
        if (period && flowSlot) {
          for (const b of element.querySelectorAll<HTMLElement>("[data-flow]")) b.setAttribute("aria-pressed", String(b === period));
          flowSlot.innerHTML = flowHtml(l, Number(period.dataset.flow));
          return;
        }
        const action = target.closest<HTMLElement>("[data-action]")?.dataset.action;
        const symbol = target.closest<HTMLElement>("tr[data-symbol]")?.dataset.symbol ?? "";
        if (action === "opening") showHoldings(symbol);
        else if (action === "opening-cancel") showHoldings(null);
        else if (action === "clear-opening" && symbol) {
          const res = await api.clearOpeningPosition({ accountId: a.id, symbol });
          if (!res.success) {
            holdings?.insertAdjacentHTML("afterbegin", problem(`Not cleared: ${res.error ?? "no answer"}`));
            return;
          }
          await reloadPositions();
          showHoldings(null);
        }
      });
      const unsort = wireTableSorts(element);
      return () => {
        unsort();
        openingRelease?.();
        chart?.destroy();
      };
    },
    form: {
      fields: (l) => {
        const a = l?.account;
        const roots = a ? rootsForLeaf(l.money.roots, a) : [];
        return [
          { name: "name", label: "Name", value: a?.name, required: true },
          { name: "type", label: "Holds", type: "select", value: a?.type ?? "cash", options: [...new Set([...ACCOUNT_TYPES, a?.type ?? "cash"])].map((t): [string, string] => [t, capital(t)]) },
          { name: "balance", label: "Balance today", unit: l?.money.base ?? "EUR", type: "number", value: a ? Number(a.balance.toFixed(2)) : null, required: true, hint: "The opening balance is worked out from it and the transactions." },
          { name: "note", label: "Note", value: a?.note },
          { name: "source", label: "Statements from", type: "select", value: a?.source ?? "", options: [["", "None"], ...Object.entries(SOURCE_LABELS)] },
          { name: "externalId", label: "Account number there", value: a?.externalId, hint: "With the provider, it says which account a dropped statement belongs to. Clear both to unlink; the account keeps its transactions." },
          { name: "root", label: "Institution", type: "select", value: a?.rootId ?? "", options: [["", "None"], ...roots.map((r): [string, string] => [r.id, r.name])], hint: "Only those of the same provider: an institution's accounts all come from it." },
        ];
      },
      save: async (values, l) => {
        if (!l) throw new Error("accounts are made by importing statements");
        await saveAccount(l.account, values);
        return l.account.id;
      },
    },
  });
}

/** Accounts, or one account. */
export function mount(root: HTMLElement, item: string | null): () => void {
  return item === null ? mountList(root) : mountAccount(root, item);
}
