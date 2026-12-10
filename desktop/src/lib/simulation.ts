import type { FinanceBaseline, ScenarioAssumptions } from "./api";

/* A scenario run forward from the usual month, here on the page so it follows
   every keystroke of the form. The same rules as the server's
   `finance_scenarios::project` (server/src/finance_scenarios.rs): a category the
   scenario sets stays at that amount, the others grow with prices from the
   second month, income moves by the scenario's change, and net worth earns the
   return before each month's savings are added. */

export type Usual = Pick<FinanceBaseline, "monthlyIncome" | "categoryMonthly" | "currentNetWorth">;

export interface Run {
  /** Net worth from today (0) to the last month. */
  netWorth: number[];
  /** What a month costs, from the first month to the last. */
  spent: number[];
  /** What a month brings in. */
  income: number;
}

export const NO_CHANGE: Omit<ScenarioAssumptions, "horizonMonths"> = {
  incomeDeltaMonthly: 0,
  categoryOverrides: [],
  inflationAnnualPct: 0,
  investmentReturnAnnualPct: 0,
};

export function noChange(months: number): ScenarioAssumptions {
  return { ...NO_CHANGE, horizonMonths: months };
}

/** Each category's amount in `month` (1 is the first), and whether the scenario sets it. */
export function spendingIn(usual: Usual, a: ScenarioAssumptions, month: number): { category: string; amount: number; set: boolean }[] {
  const set = new Map(a.categoryOverrides.map((o) => [o.category, o.monthlyAmount]));
  const grown = Math.pow(1 + a.inflationAnnualPct / 100 / 12, Math.max(0, month - 1));
  const names = [...new Set([...usual.categoryMonthly.map((c) => c.category), ...set.keys()])];
  const now = new Map(usual.categoryMonthly.map((c) => [c.category, c.monthlyAmount]));
  return names.map((category) =>
    set.has(category) ? { category, amount: set.get(category)!, set: true } : { category, amount: (now.get(category) ?? 0) * grown, set: false },
  );
}

export function project(usual: Usual, a: ScenarioAssumptions): Run {
  const months = Math.max(0, Math.floor(a.horizonMonths));
  const income = usual.monthlyIncome + a.incomeDeltaMonthly;
  const earns = a.investmentReturnAnnualPct / 100 / 12;
  const netWorth = [usual.currentNetWorth];
  const spent: number[] = [];
  for (let month = 1; month <= months; month++) {
    const cost = spendingIn(usual, a, month).reduce((sum, c) => sum + c.amount, 0);
    spent.push(cost);
    netWorth.push(netWorth[month - 1] * (1 + earns) + income - cost);
  }
  return { netWorth, spent, income };
}

const whole = (n: number): string => Math.round(Math.abs(n)).toLocaleString();
const percent = (n: number): string => `${n.toLocaleString(undefined, { maximumFractionDigits: 2 })}%`;

/** What a scenario changes, in a line: "Rent 650; earns 200 less; prices +2% a year". */
export function describe(a: ScenarioAssumptions): string {
  const parts = [
    ...a.categoryOverrides.map((o) => `${o.category} ${whole(o.monthlyAmount)}`),
    a.incomeDeltaMonthly ? `earns ${whole(a.incomeDeltaMonthly)} ${a.incomeDeltaMonthly > 0 ? "more" : "less"}` : "",
    a.inflationAnnualPct ? `prices ${a.inflationAnnualPct > 0 ? "+" : "−"}${percent(Math.abs(a.inflationAnnualPct))} a year` : "",
    a.investmentReturnAnnualPct ? `savings ${a.investmentReturnAnnualPct > 0 ? "+" : "−"}${percent(Math.abs(a.investmentReturnAnnualPct))} a year` : "",
  ].filter(Boolean);
  const line = parts.join("; ") || "Nothing changed";
  return line[0].toUpperCase() + line.slice(1);
}
