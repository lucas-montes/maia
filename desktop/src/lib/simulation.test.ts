import { describe as group, expect, it } from "vitest";
import { describe, noChange, project, spendingIn } from "./simulation";

const usual = (income: number, categories: Record<string, number>, netWorth: number) => ({
  monthlyIncome: income,
  categoryMonthly: Object.entries(categories).map(([category, monthlyAmount]) => ({ category, monthlyAmount })),
  currentNetWorth: netWorth,
});

group("project", () => {
  // The server's projection_matches_a_hand_computed_relocation_scenario.
  it("follows the server on a relocation with a return", () => {
    const run = project(usual(3000, { rent: 2000, groceries: 500 }, 10_000), {
      horizonMonths: 3,
      incomeDeltaMonthly: 0,
      categoryOverrides: [{ category: "rent", monthlyAmount: 1200 }],
      inflationAnnualPct: 0,
      investmentReturnAnnualPct: 12,
    });
    expect(run.netWorth.length).toBe(4);
    expect(run.netWorth[1]).toBeCloseTo(11_400, 6);
    expect(run.netWorth[2]).toBeCloseTo(12_814, 6);
    expect(run.netWorth[3]).toBeCloseTo(14_242.14, 4);
    expect(run.spent).toEqual([1700, 1700, 1700]);
  });

  // The server's inflation_only_compounds_non_overridden_categories_from_month_two.
  it("grows prices from the second month", () => {
    const run = project(usual(3000, { groceries: 200 }, 0), { ...noChange(2), incomeDeltaMonthly: -500, inflationAnnualPct: 12 });
    expect(run.spent[0]).toBeCloseTo(200, 9);
    expect(run.netWorth[1]).toBeCloseTo(2300, 6);
    expect(run.spent[1]).toBeCloseTo(202, 6);
    expect(run.netWorth[2]).toBeCloseTo(4598, 4);
  });
});

group("spendingIn", () => {
  it("keeps a set category and adds one the usual month lacks", () => {
    const a = { ...noChange(12), inflationAnnualPct: 12, categoryOverrides: [{ category: "Rent", monthlyAmount: 650 }, { category: "Car", monthlyAmount: 300 }] };
    const month = spendingIn(usual(0, { Rent: 840, Food: 100 }, 0), a, 2);
    expect(month).toEqual([
      { category: "Rent", amount: 650, set: true },
      { category: "Food", amount: 101, set: false },
      { category: "Car", amount: 300, set: true },
    ]);
  });
});

group("describe", () => {
  it("says what changes", () => {
    expect(describe({ horizonMonths: 24, incomeDeltaMonthly: -200, categoryOverrides: [{ category: "Rent", monthlyAmount: 650 }], inflationAnnualPct: 2, investmentReturnAnnualPct: 10 })).toBe(
      "Rent 650; earns 200 less; prices +2% a year; savings +10% a year",
    );
    expect(describe(noChange(24))).toBe("Nothing changed");
  });
});
