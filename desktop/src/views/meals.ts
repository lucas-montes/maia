import type { Meal } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { caloriesByDay, costText, dayTitle, days, DAY_MS, mealCost, mealMacros, spendByWeek, startOfDay, startOfWeek, usualCalories, type Day } from "../lib/food";
import { glanceBars, type DrawnChart } from "../ui/chart";
import { mountListPage } from "../ui/listPage";
import { listState } from "../ui/listState";
import { baseCurrency, costCell, figures, loadMeals, shortDate, timeOf, whole } from "./foodData";
import { mountMeal } from "./meal";

let currency = "EUR";


const PERIODS: [value: string, words: string, days: number][] = [
  ["30", "Last 30 days", 30],
  ["84", "Last 12 weeks", 84],
  ["365", "Last 12 months", 365],
];

function dayText(m: Meal, all: Map<number, Day>): string {
  const d = all.get(startOfDay(m.eatenAt));
  if (!d) return "";
  return `${whole(d.calories)} kcal · protein ${whole(d.protein)} g · carbs ${whole(d.carbs)} g · fat ${whole(d.fat)} g · ${costText(d.cost)}${d.cost.priced ? ` ${currency}` : ""}`;
}

/** Today's figures, the last 14 days of calories and the last 12 weeks of spend. */
function above(meals: Meal[]): string {
  const now = Date.now();
  const today = days(meals).get(startOfDay(now));
  const usual = usualCalories(meals, now);
  const week = spendByWeek(meals, now, 1)[0].cost;
  return `
    ${figures([
      ["Today so far", whole(today?.calories ?? 0), "kcal"],
      ["Usual day, last 4 weeks", usual === null ? "–" : whole(usual), usual === null ? "" : "kcal"],
      ["Protein today", whole(today?.protein ?? 0), "g"],
      ["Food spend this week", costText(week), week.priced ? currency : ""],
    ])}
    <div class="food-charts">
      <div><small>Calories per day, last 14 days</small><div class="ui-chart food-chart"><canvas data-chart="calories" role="img" aria-label="Calories per day for the last 14 days"></canvas></div><div class="food-axis"><small>${escapeHtml(shortDate(now - 13 * DAY_MS))}</small><small>Today</small></div></div>
      <div><small>Food spend per week, last 12 weeks</small><div class="ui-chart food-chart"><canvas data-chart="spend" role="img" aria-label="Food spend per week for the last 12 weeks"></canvas></div><div class="food-axis"><small>Week of ${escapeHtml(shortDate(startOfWeek(now) - 11 * 7 * DAY_MS))}</small><small>This week</small></div></div>
    </div>`;
}

function drawCharts(element: HTMLElement, meals: Meal[]): () => void {
  const now = Date.now();
  const charts: DrawnChart[] = [];
  const byDay = caloriesByDay(meals, now, 14);
  const calories = element.querySelector<HTMLCanvasElement>("[data-chart='calories']");
  if (calories)
    charts.push(
      glanceBars(calories, {
        labels: byDay.map((d) => shortDate(d.start)),
        values: byDay.map((d) => d.calories),
        format: (v) => `${whole(v)} kcal`,
        heading: (i) => (i === byDay.length - 1 ? "Today so far" : dayTitle(byDay[i].start, now)),
        color: 0,
        usual: usualCalories(meals, now),
      }),
    );
  const weeks = spendByWeek(meals, now, 12);
  const spend = element.querySelector<HTMLCanvasElement>("[data-chart='spend']");
  const past = weeks.slice(0, -1).filter((w) => w.cost.priced);
  if (spend)
    charts.push(
      glanceBars(spend, {
        labels: weeks.map((w) => shortDate(w.start)),
        values: weeks.map((w) => (w.cost.priced ? w.cost.total : null)),
        format: (v) => `${v.toFixed(2)} ${currency}`,
        heading: (i) => `${i === weeks.length - 1 ? "This week" : `Week of ${shortDate(weeks[i].start)}`}${weeks[i].cost.complete ? "" : ", some foods without a price"}`,
        color: 1,
        usual: past.length ? past.reduce((s, w) => s + w.cost.total, 0) / past.length : null,
      }),
    );
  return () => charts.forEach((c) => c.destroy());
}

/** Meals: today's figures and charts on top, then every meal by day, a page at a time. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountMeal(root, item);
  let byDay = days([]);
  return mountListPage<Meal>(root, {
    view: "meals",
    title: "Meals",
    noun: ["meal", "meals"],
    id: (m) => m.id,
    load: async () => {
      const [rows, base] = await Promise.all([loadMeals(), baseCurrency()]);
      currency = base;
      byDay = days(rows);
      return rows;
    },
    above: { html: above, mount: drawCharts },
    text: (m) => [m.name ?? "", ...m.foods.map((f) => f.name ?? "")].join(" "),
    columns: [
      // Ordered by a column, the meals leave their days: the time then says the day too.
      { title: "Time", sort: (m) => m.eatenAt, cell: (m) => `<span class="ui-note">${escapeHtml(listState("meals").filters.sort ? `${shortDate(m.eatenAt)}, ${timeOf(m.eatenAt)}` : timeOf(m.eatenAt))}</span>` },
      {
        title: "Meal",
        sort: (m) => m.name?.trim() || m.foods.map((f) => f.name ?? "").join(", "),
        cell: (m) => {
          const foods = escapeHtml(m.foods.map((f) => f.name ?? "A deleted food").join(", ") || "Nothing logged");
          // Most meals have no name: then what was in it is the name.
          return m.name?.trim() ? `${escapeHtml(m.name.trim())} <span class="ui-note">${foods}</span>` : foods;
        },
      },
      { title: "kcal", sort: (m) => mealMacros(m).calories, cell: (m) => whole(mealMacros(m).calories), number: true },
      { title: "Protein", sort: (m) => mealMacros(m).protein, cell: (m) => `<span class="ui-note">${whole(mealMacros(m).protein)}</span>`, number: true, hide: "narrow" },
      { title: "Carbs", sort: (m) => mealMacros(m).carbs, cell: (m) => `<span class="ui-note">${whole(mealMacros(m).carbs)}</span>`, number: true, hide: "medium" },
      { title: "Fat", sort: (m) => mealMacros(m).fat, cell: (m) => `<span class="ui-note">${whole(mealMacros(m).fat)}</span>`, number: true, hide: "medium" },
      { title: "Cost", sort: (m) => { const c = mealCost(m); return c.priced ? c.total : null; }, cell: (m) => costCell(mealCost(m)), number: true },
    ],
    filters: [
      {
        name: "period",
        all: "All time",
        options: () => PERIODS.map(([value, words]) => [value, words]),
        match: (m, value) => m.eatenAt >= startOfDay(Date.now()) - (Number(value) - 1) * DAY_MS,
      },
    ],
    group: (m) => {
      const start = startOfDay(m.eatenAt);
      return { key: String(start), title: dayTitle(m.eatenAt, Date.now()), detail: dayText(m, byDay) };
    },
    empty: { title: "No meals yet", how: "Meals logged on the phone show up here after it syncs." },
    create: null,
  });
}
