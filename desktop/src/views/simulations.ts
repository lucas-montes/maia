import { api, isEnvelopeFailure, type FinanceBaseline, type FinanceScenario, type ScenarioAssumptions } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { signed, whole } from "../lib/money";
import { describe, noChange, project, spendingIn, type Run } from "../lib/simulation";
import { pathsChart, type DrawnChart } from "../ui/chart";
import { parseNumber, type Field } from "../ui/form";
import { mountItemPage } from "../ui/itemPage";
import { mountListPage } from "../ui/listPage";
import { listState } from "../ui/listState";
import { button, facts } from "../ui/parts";
import { sortButton, wireTableSorts } from "../ui/sort";

/* Simulations (canvas Round 12 A): the usual month, one chart with "no change"
   and every scenario, and the scenarios under it. A scenario opens as its own
   page; Edit turns its left column into the form, and the figures, chart and
   spending beside it follow what is typed. */

const WINDOWS = [6, 12, 24];
const COLORS = 5;

// Kept while the app is open.
let windowMonths = 12;
const hidden = new Set<string>();
let base = "";

interface Loaded {
  usual: FinanceBaseline;
  scenarios: FinanceScenario[];
}

async function envelope<T>(call: Promise<{ success: boolean; data?: T | null; error?: string | null }>): Promise<T> {
  const res = await call;
  const failure = isEnvelopeFailure(res);
  if (failure || res.data == null) throw new Error(failure ?? "no answer");
  return res.data;
}

async function load(): Promise<Loaded> {
  const [usual, list, currency] = await Promise.all([
    envelope(api.getFinanceBaseline(windowMonths)),
    envelope(api.listFinanceScenarios()),
    base ? Promise.resolve(base) : envelope(api.getBaseCurrency()).catch(() => ""),
  ]);
  base = currency;
  return { usual, scenarios: list.items ?? [] };
}

/** The color of a scenario: the same on the list and on its page. */
const colorOf = (scenarios: FinanceScenario[], id: string): number => Math.max(0, scenarios.findIndex((s) => s.id === id)) % COLORS;
const swatch = (color: number): string => `var(--p-data-${color + 1})`;
const unit = (): string => (base ? ` <span class="ui-note">${escapeHtml(base)}</span>` : "");
const last = <T>(list: T[]): T | undefined => list[list.length - 1];
const signedWhole = (v: number): string => `${v < 0 ? "−" : ""}${whole(v)}`;
const months = (n: number): string => `${n} month${n === 1 ? "" : "s"}`;

/** The longest scenario, at least two years: how far "no change" is drawn. */
const span = (scenarios: FinanceScenario[]): number => Math.max(24, ...scenarios.map((s) => s.assumptions.horizonMonths));

// ---- The list ----

interface Row extends FinanceScenario {
  run: Run;
  /** Against no change at the same month. */
  against: number;
  color: number;
}

let loaded: Loaded | null = null;
let noChangeRun: Run | null = null;

function usualHtml(usual: FinanceBaseline): string {
  const aside = usual.monthlyIncome - usual.totalMonthlyExpense;
  return `<div class="money-figures">
    <div><small>Net worth today</small><p><strong>${whole(usual.currentNetWorth)}</strong>${unit()}</p></div>
    <div><small>Comes in, a month</small><b>${whole(usual.monthlyIncome)}</b></div>
    <div><small>Goes out, a month</small><b>${whole(usual.totalMonthlyExpense)}</b></div>
    <div><small>Put aside, a month</small><b>${signed(aside)}</b></div>
  </div>`;
}

function aboveHtml(): string {
  if (!loaded) return "";
  const choose = `<label class="money-window">Your usual month, from the last <select class="ui-field" data-slot="window">${WINDOWS.map((n) => `<option value="${n}"${n === windowMonths ? " selected" : ""}>${n} months</option>`).join("")}</select></label>`;
  return `<div class="money-above">
    ${choose}
    ${usualHtml(loaded.usual)}
    <div class="ui-chart money-paths"><canvas role="img" aria-label="Net worth over the months ahead: no change and each scenario shown"></canvas></div>
    <div class="ui-key"><span><i class="money-dashed"></i>No change: your usual month, kept as it is, ends at ${whole(last(noChangeRun!.netWorth)!)} in ${months(noChangeRun!.spent.length)}</span></div>
    <p class="ui-note">A scenario starts from your usual month and changes what it says. Prices rise each month by its inflation, except the amounts it sets; savings earn its return.</p>
  </div>`;
}

function mountAbove(element: HTMLElement, rows: Row[], again: () => void): () => void {
  const canvas = element.querySelector("canvas");
  const page = element.parentElement as HTMLElement;
  let chart: DrawnChart | null = null;
  const draw = (): void => {
    chart?.destroy();
    if (!canvas || !noChangeRun) return;
    chart = pathsChart(canvas, {
      base: { name: "No change", values: noChangeRun.netWorth },
      series: rows.filter((r) => !hidden.has(r.id)).map((r) => ({ name: r.name, values: r.run.netWorth, color: r.color })),
      format: signedWhole,
    });
  };
  const click = (event: Event): void => {
    const toggle = (event.target as HTMLElement).closest<HTMLElement>("[data-action='show']");
    const id = toggle?.closest<HTMLElement>("tr[data-id]")?.dataset.id;
    if (!toggle || !id) return;
    if (hidden.has(id)) hidden.delete(id);
    else hidden.add(id);
    toggle.setAttribute("aria-pressed", String(!hidden.has(id)));
    draw();
  };
  const change = (event: Event): void => {
    const select = event.target as HTMLSelectElement;
    if (select.dataset.slot !== "window") return;
    windowMonths = Number(select.value);
    again();
  };
  page.addEventListener("click", click);
  element.addEventListener("change", change);
  draw();
  return () => {
    page.removeEventListener("click", click);
    element.removeEventListener("change", change);
    chart?.destroy();
  };
}

function mountList(root: HTMLElement): () => void {
  let dispose = (): void => {};
  const show = (): void => {
    dispose();
    dispose = mountListPage<Row>(root, {
      view: "simulations",
      title: "Simulations",
      noun: ["scenario", "scenarios"],
      id: (r) => r.id,
      load: async () => {
        loaded = await load();
        const { usual, scenarios } = loaded;
        noChangeRun = project(usual, noChange(span(scenarios)));
        return scenarios.map((s) => {
          const run = project(usual, s.assumptions);
          const end = run.netWorth.length - 1;
          return { ...s, run, against: run.netWorth[end] - noChangeRun!.netWorth[end], color: colorOf(scenarios, s.id) };
        });
      },
      above: { html: aboveHtml, mount: (element, rows) => mountAbove(element, rows, again) },
      text: (r) => `${r.name} ${describe(r.assumptions)}`,
      columns: [
        { title: "Scenario", sort: (r) => r.name, cell: (r) => `<span class="money-named"><i style="background: ${swatch(r.color)}"></i>${escapeHtml(r.name)}</span>` },
        { title: "What it changes", hide: "medium", cell: (r) => `<span class="ui-note">${escapeHtml(describe(r.assumptions))}</span>` },
        { title: "Months", number: true, hide: "narrow", sort: (r) => r.assumptions.horizonMonths, cell: (r) => `<span class="ui-note">${r.assumptions.horizonMonths}</span>` },
        { title: "Net worth at the end", number: true, sort: (r) => last(r.run.netWorth)!, cell: (r) => whole(last(r.run.netWorth)!) },
        { title: "Against no change", number: true, sort: (r) => r.against, cell: (r) => signed(r.against) },
        { title: "Spent at the end, a month", number: true, hide: "narrow", sort: (r) => last(r.run.spent) ?? null, cell: (r) => `<span class="ui-note">${r.run.spent.length ? whole(last(r.run.spent)!) : "–"}</span>` },
        {
          title: "On the chart",
          cell: (r) => `<button type="button" class="money-show" data-action="show" aria-pressed="${!hidden.has(r.id)}" aria-label="Show ${escapeHtml(r.name)} on the chart" style="--swatch: ${swatch(r.color)}"><i></i></button>`,
        },
      ],
      empty: { title: "No scenarios yet", how: "A scenario changes your usual month: what you earn, how prices rise, what a category costs. New scenario makes one." },
      create: "New scenario",
    });
  };
  const again = (): void => {
    listState("simulations").rows = null;
    show();
  };
  show();
  return () => dispose();
}

// ---- A scenario ----

interface Scenario {
  scenario: FinanceScenario;
  loaded: Loaded;
}

/** The right side of a scenario's page: what it comes to against no change. */
function outcomeHtml(): string {
  return `<section class="money-rest" aria-label="What it comes to" data-slot="outcome"></section>`;
}

function showOutcome(element: HTMLElement, usual: FinanceBaseline, a: ScenarioAssumptions, name: string, color: number): () => void {
  const run = project(usual, a);
  const none = project(usual, noChange(a.horizonMonths));
  const end = run.netWorth.length - 1;
  const first = run.spent[0];
  const final = last(run.spent);
  const now = spendingIn(usual, noChange(1), 1);
  const then = end ? spendingIn(usual, a, end) : [];
  const nowOf = new Map(now.map((c) => [c.category, c.amount]));
  const total = (list: { amount: number }[]): number => list.reduce((s, c) => s + c.amount, 0);
  const cell = (v: number | null, html: string, note = false): string => `<td class="ui-number" data-v="${v ?? ""}">${note ? `<span class="ui-note">${html}</span>` : html}</td>`;
  element.innerHTML = `
    <div class="money-figures">
      <div><small>Net worth in ${months(end)}</small><p><strong>${whole(run.netWorth[end])}</strong>${unit()}</p></div>
      <div><small>Against no change</small><b>${signed(run.netWorth[end] - none.netWorth[end])}</b></div>
      ${first === undefined ? "" : `<div><small>Put aside, first month</small><b>${signed(run.income - first)}</b></div><div><small>Put aside, last month</small><b>${signed(run.income - final!)}</b></div>`}
    </div>
    <section class="money-section">
      <div class="ui-chart money-paths"><canvas role="img" aria-label="Net worth over ${months(end)}: ${escapeHtml(name)} ends at ${whole(run.netWorth[end])}, no change at ${whole(none.netWorth[end])}"></canvas></div>
      <div class="ui-key"><span><i style="background: ${swatch(color)}"></i>${escapeHtml(name || "This scenario")}</span><span><i class="money-dashed"></i>No change</span></div>
    </section>
    ${
      end
        ? `<section class="money-section"><header><h2>A month's spending</h2></header>
      <div class="money-scroll"><table class="ui-table" data-sorts="scenario-spending">
        <thead><tr><th scope="col">${sortButton("0", "Category")}</th><th scope="col" class="ui-number">${sortButton("1", "Now")}</th><th scope="col" class="ui-number">${sortButton("2", `In ${months(end)}`)}</th><th scope="col" class="ui-number">${sortButton("3", "Change")}</th></tr></thead>
        <tbody>${then
          .map((c) => {
            const before = nowOf.get(c.category) ?? null;
            return `<tr><td data-v="${escapeHtml(c.category)}">${escapeHtml(c.category)}${c.set ? ` <span class="ui-note">set</span>` : ""}</td>${cell(before, before === null ? "–" : whole(before), true)}${cell(c.amount, whole(c.amount))}${cell(before === null ? null : c.amount - before, before === null ? "new" : signed(c.amount - before), true)}</tr>`;
          })
          .join("")}</tbody>
        <tfoot><tr><td>All</td><td class="ui-number">${whole(total(now))}</td><td class="ui-number">${whole(total(then))}</td><td class="ui-number">${signed(total(then) - total(now))}</td></tr></tfoot>
      </table></div></section>`
        : ""
    }`;
  const canvas = element.querySelector("canvas")!;
  const chart = pathsChart(canvas, { base: { name: "No change", values: none.netWorth }, series: [{ name: name || "This scenario", values: run.netWorth, color }], format: signedWhole });
  const unsort = wireTableSorts(element);
  return () => {
    chart.destroy();
    unsort();
  };
}

function aboutHtml({ scenario: s, loaded: l }: Scenario): string {
  const a = s.assumptions;
  const now = new Map(l.usual.categoryMonthly.map((c) => [c.category, c.monthlyAmount]));
  const pct = (n: number, words: string): string => (n ? `${n > 0 ? "+" : "−"}${Math.abs(n).toLocaleString()}% a year` : words);
  return `<section class="money-about" aria-label="What it changes">
    <div><h2>What it changes</h2>${facts([
      ["For", months(a.horizonMonths)],
      ["Income", a.incomeDeltaMonthly ? `${whole(a.incomeDeltaMonthly)} ${a.incomeDeltaMonthly > 0 ? "more" : "less"} a month` : "As usual"],
      ["Prices", pct(a.inflationAnnualPct, "Stay as they are")],
      ["Savings earn", pct(a.investmentReturnAnnualPct, "Nothing")],
    ])}</div>
    <div><h2>Spending it sets</h2>${
      a.categoryOverrides.length
        ? `<dl class="ui-facts">${a.categoryOverrides.map((o) => `<dt>${escapeHtml(o.category)}</dt><dd>${whole(o.monthlyAmount)} a month <small>${now.has(o.category) ? `now ${whole(now.get(o.category)!)}` : "new"}</small></dd>`).join("")}</dl>`
        : `<p class="ui-note">None: every category follows prices.</p>`
    }</div>
    <p class="ui-note">Starts from your usual month of the last ${windowMonths} months.</p>
  </section>`;
}

/** The categories a scenario sets, as rows of the form. */
function setsHtml(sets: { category: string; monthlyAmount: number | string }[], categories: string[]): string {
  return sets
    .map((o, i) => {
      const names = categories.includes(o.category) || !o.category ? categories : [o.category, ...categories];
      return `<div class="money-set">
        <select class="ui-field" name="set-category-${i}" aria-label="Category">${["", ...names].map((c) => `<option value="${escapeHtml(c)}"${c === o.category ? " selected" : ""}>${escapeHtml(c || "Choose a category")}</option>`).join("")}</select>
        <input class="ui-field ui-field-number" type="text" inputmode="decimal" autocomplete="off" name="set-amount-${i}" aria-label="${escapeHtml(o.category || "Amount")}, a month" value="${escapeHtml(String(o.monthlyAmount))}" />
        ${button({ label: "Remove", action: "unset", data: { at: String(i) } })}
      </div>`;
    })
    .join("");
}

/** The categories as typed; `strict` says what is wrong instead of skipping it. */
function readSets(form: HTMLElement, strict: boolean): ScenarioAssumptions["categoryOverrides"] {
  const out: ScenarioAssumptions["categoryOverrides"] = [];
  for (const row of form.querySelectorAll<HTMLElement>(".money-set")) {
    const category = row.querySelector<HTMLSelectElement>("select")!.value;
    const amount = parseNumber(row.querySelector<HTMLInputElement>("input")!.value);
    if (!category || amount === null || amount < 0) {
      if (strict) throw new Error(!category ? "choose a category for each amount, or remove it" : `enter what ${category} costs a month, 0 or more`);
      continue;
    }
    if (out.some((o) => o.category === category)) {
      if (strict) throw new Error(`${category} is set twice`);
      continue;
    }
    out.push({ category, monthlyAmount: amount });
  }
  return out;
}

/** The form's numbers as typed, for the outcome beside it; what does not read yet counts as nothing. */
function draft(form: HTMLElement): ScenarioAssumptions {
  const n = (name: string): number => parseNumber(form.querySelector<HTMLInputElement>(`[name='${name}']`)?.value ?? "") ?? 0;
  return {
    horizonMonths: Math.min(600, Math.max(1, Math.floor(n("months")) || 1)),
    incomeDeltaMonthly: n("income"),
    inflationAnnualPct: n("prices"),
    investmentReturnAnnualPct: n("savings"),
    categoryOverrides: readSets(form, false),
  };
}

function fields(s: Scenario | null): Field[] {
  const a = s?.scenario.assumptions;
  return [
    { name: "name", label: "Name", required: true, value: s?.scenario.name.replace(/\s+/g, " ") ?? "", placeholder: "Move to Lisbon" },
    { name: "months", label: "Months", type: "number", required: true, min: 1, value: a?.horizonMonths ?? 24, check: (t) => (/^\d+$/.test(t.trim()) && Number(t) <= 600 ? null : "Enter whole months, up to 600") },
    { name: "income", label: "Income change", unit: "a month", type: "number", value: a?.incomeDeltaMonthly ?? 0, hint: "Less with a minus: −200" },
    { name: "prices", label: "Prices rise", unit: "% a year", type: "number", value: a?.inflationAnnualPct ?? 0 },
    { name: "savings", label: "Savings earn", unit: "% a year", type: "number", value: a?.investmentReturnAnnualPct ?? 0 },
  ];
}

function mountScenario(root: HTMLElement, id: string): () => void {
  let current: Scenario | null = null;
  return mountItemPage<Scenario>(root, id, {
    view: "simulations",
    list: "Simulations",
    noun: "scenario",
    load: async (id) => {
      const l = await load();
      const scenario = l.scenarios.find((s) => s.id === id);
      current = scenario ? { scenario, loaded: l } : null;
      return current;
    },
    title: (s) => s.scenario.name,
    details: (s) => `<div class="money-account">${aboutHtml(s)}${outcomeHtml()}</div>`,
    onDetails: (element, s) => showOutcome(element.querySelector("[data-slot='outcome']")!, s.loaded.usual, s.scenario.assumptions, s.scenario.name, colorOf(s.loaded.scenarios, s.scenario.id)),
    form: {
      fields: (s) => fields(s),
      onForm: (form, s) => void editScenario(form, s),
      save: async (values, s) => {
        const form = root.querySelector("form") as HTMLElement;
        const assumptions: ScenarioAssumptions = {
          horizonMonths: Number(values.months),
          incomeDeltaMonthly: Number(values.income ?? 0),
          inflationAnnualPct: Number(values.prices ?? 0),
          investmentReturnAnnualPct: Number(values.savings ?? 0),
          categoryOverrides: readSets(form, true),
        };
        const name = String(values.name);
        const saved = await envelope(s ? api.updateFinanceScenario({ id: s.scenario.id, name, assumptions }) : api.createFinanceScenario({ name, assumptions }));
        return saved.id;
      },
      remove: {
        label: "Delete scenario",
        consequence: () => "Only the scenario goes. Your transactions and accounts stay as they are.",
        run: (s) => envelope(api.deleteFinanceScenario(s.scenario.id)),
      },
    },
  });

  /** Puts the form beside what it comes to, which follows each change. */
  async function editScenario(form: HTMLElement, s: Scenario | null): Promise<void> {
    const fieldsEl = form.querySelector(".ui-form") as HTMLElement;
    const layout = document.createElement("div");
    layout.className = "money-account money-editing";
    layout.innerHTML = `<section class="money-about" aria-label="What it changes"></section>${outcomeHtml()}`;
    fieldsEl.before(layout);
    const about = layout.firstElementChild as HTMLElement;
    const sets = document.createElement("div");
    sets.className = "money-sets";
    sets.innerHTML = `<h2>Spending it sets</h2><p class="ui-note">A category set here stays at this amount every month; the rest follow prices.</p><div data-slot="sets"></div>`;
    about.append(fieldsEl, sets);
    const outcome = layout.querySelector<HTMLElement>("[data-slot='outcome']")!;
    let l: Loaded;
    try {
      l = s?.loaded ?? current?.loaded ?? (await load());
    } catch {
      outcome.innerHTML = `<p class="ui-note">Your usual month did not load, so what this comes to cannot be shown.</p>`;
      return;
    }
    if (!form.isConnected) return;
    const categories = [...l.usual.categoryMonthly].sort((a, b) => b.monthlyAmount - a.monthlyAmount).map((c) => c.category);
    const list = sets.querySelector<HTMLElement>("[data-slot='sets']")!;
    const rows = (): { category: string; monthlyAmount: string }[] =>
      [...list.querySelectorAll<HTMLElement>(".money-set")].map((r) => ({ category: r.querySelector("select")!.value, monthlyAmount: r.querySelector("input")!.value }));
    const drawSets = (values: { category: string; monthlyAmount: number | string }[]): void => {
      list.innerHTML = setsHtml(values, categories) + button({ label: "Add a category", action: "set" });
    };
    drawSets(s?.scenario.assumptions.categoryOverrides ?? []);
    const color = s ? colorOf(l.scenarios, s.scenario.id) : l.scenarios.length % COLORS;
    let undraw = (): void => {};
    const redraw = (): void => {
      undraw();
      undraw = showOutcome(outcome, l.usual, draft(form), form.querySelector<HTMLInputElement>("[name='name']")!.value.trim(), color);
    };
    let pending = 0;
    form.addEventListener("input", () => {
      window.clearTimeout(pending);
      pending = window.setTimeout(redraw, 120);
    });
    form.addEventListener("change", redraw);
    list.addEventListener("click", (event) => {
      const action = (event.target as HTMLElement).closest<HTMLElement>("[data-action]");
      if (action?.dataset.action === "set") {
        const used = new Set(rows().map((r) => r.category));
        drawSets([...rows(), { category: categories.find((c) => !used.has(c)) ?? "", monthlyAmount: "" }]);
        list.querySelector<HTMLElement>(".money-set:last-of-type input")?.focus();
      } else if (action?.dataset.action === "unset") {
        drawSets(rows().filter((_, i) => i !== Number(action.dataset.at)));
        redraw();
      }
    });
    // The form goes when it is saved or left; the outcome's chart with it.
    new MutationObserver((_, watch) => {
      if (form.isConnected) return;
      watch.disconnect();
      window.clearTimeout(pending);
      undraw();
    }).observe(root, { childList: true, subtree: true });
    redraw();
  }
}

export function mount(root: HTMLElement, item: string | null): () => void {
  return item === null ? mountList(root) : mountScenario(root, item);
}

