import type { Meal } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { buckets, caloriesFrom, costText, dayTitle, days, DAYS_BY_DAY, mealCost, mealMacros, rangeSummary, startOfDay, type Bucket, type Day } from "../lib/food";
import { glanceBars, stackedBars, type DrawnChart } from "../ui/chart";
import { mountListPage } from "../ui/listPage";
import { listState } from "../ui/listState";
import { dayCount, type DayRange } from "../ui/range";
import { baseCurrency, costCell, figures, loadMeals, MACRO_COLORS, macroSplit, shortDate, timeOf, whole } from "./foodData";
import { mountMeal } from "./meal";

let currency = "EUR";

function dayText(m: Meal, all: Map<number, Day>): string {
  const d = all.get(startOfDay(m.eatenAt));
  if (!d) return "";
  return `${whole(d.calories)} kcal · protein ${whole(d.protein)} g · carbs ${whole(d.carbs)} g · fat ${whole(d.fat)} g · ${costText(d.cost)}${d.cost.priced ? ` ${currency}` : ""}`;
}

/** What the range is drawn in: days up to 62 of them, weeks past that. */
const byOf = (r: DayRange): "day" | "week" => (dayCount(r) > DAYS_BY_DAY ? "week" : "day");

const bucketTitle = (b: Bucket, by: "day" | "week", now: number): string =>
  by === "day" ? (b.start === startOfDay(now) ? "Today so far" : dayTitle(b.start, now)) : `Week of ${shortDate(b.start)}${b.days < 7 ? `, ${b.days} days of it` : ""}`;

/** The trend's last value against its first, in words. */
function trendChange(list: Bucket[], r: DayRange): string {
  const values = list.map((b) => b.trend).filter((v): v is number => v !== null);
  if (values.length < 2) return "";
  const change = values[values.length - 1] - values[0];
  if (Math.abs(change) < 25) return `About the same as on ${shortDate(r.from)}`;
  return `${change > 0 ? "Up" : "Down"} ${whole(Math.abs(change))} kcal since ${shortDate(r.from)}`;
}

/** The range's figures, its calories by macro with their trend, where the
 *  calories come from, and the food spend by week. */
function above(meals: Meal[], r: DayRange | null): string {
  if (!r) return "";
  const now = Date.now();
  const by = byOf(r);
  const s = rangeSummary(meals, r.from, r.to);
  const list = buckets(meals, r.from, r.to, now, by);
  const trend = [...list].reverse().find((b) => b.trend !== null)?.trend ?? null;
  const avg = s.average;
  const change = trendChange(list, r);
  const weeks = buckets(meals, r.from, r.to, now, "week");
  const lastWeek = weeks[weeks.length - 1];
  return `
    ${figures([
      ["Average logged day", avg ? whole(avg.calories) : "–", avg ? "kcal" : ""],
      [by === "day" ? "Trend, last 7 days" : "Trend, last 4 weeks", trend === null ? "–" : whole(trend), trend === null ? "" : "kcal"],
      ["Protein", avg ? whole(avg.protein) : "–", avg ? "g a day" : ""],
      ["Carbs", avg ? whole(avg.carbs) : "–", avg ? "g a day" : ""],
      ["Fat", avg ? whole(avg.fat) : "–", avg ? "g a day" : ""],
      ["Food spend", costText(s.cost), s.cost.priced ? currency : ""],
      ["Days logged", `${s.logged.toLocaleString()} of ${s.days.toLocaleString()}`],
    ])}
    <div class="food-range-chart">
      <div class="food-chart-head">
        <small>${by === "day" ? "Calories per day by macro" : "Calories of the average logged day, by week and macro"}${change ? ` · ${escapeHtml(change)}` : ""}</small>
        <div class="ui-key">
          <span><i style="background: ${MACRO_COLORS.protein}"></i>Protein</span>
          <span><i style="background: ${MACRO_COLORS.carbs}"></i>Carbs</span>
          <span><i style="background: ${MACRO_COLORS.fat}"></i>Fat</span>
          <span><i class="food-key-line"></i>Trend</span>
          <span><i class="food-key-dash"></i>Average</span>
        </div>
      </div>
      <div class="ui-chart food-chart-tall"><canvas data-chart="macros" role="img" aria-label="${escapeHtml(`Calories per ${by} split into protein, carbs and fat, with the trend${avg ? `; average ${whole(avg.calories)} kcal` : ""}`)}"></canvas></div>
    </div>
    <div class="food-charts">
      <div>${avg ? macroSplit(avg) : `<small>Where the calories came from</small><p class="ui-note">Nothing logged in this range.</p>`}</div>
      <div><small>Food spend per week</small><div class="ui-chart food-chart"><canvas data-chart="spend" role="img" aria-label="Food spend per week in the range"></canvas></div><div class="food-axis"><small>Week of ${escapeHtml(shortDate(weeks[0].start))}</small><small>${r.to > now ? "This week" : `Week of ${escapeHtml(shortDate(lastWeek.start))}`}</small></div></div>
    </div>`;
}

function drawCharts(element: HTMLElement, meals: Meal[], r: DayRange | null): () => void {
  if (!r) return () => {};
  const now = Date.now();
  const by = byOf(r);
  const charts: DrawnChart[] = [];
  const list = buckets(meals, r.from, r.to, now, by);
  const avg = rangeSummary(meals, r.from, r.to).average;
  const today = list.findIndex((b) => b.start === startOfDay(now));
  const macros = element.querySelector<HTMLCanvasElement>("[data-chart='macros']");
  if (macros) {
    const part = (name: string, key: "protein" | "carbs" | "fat", color: number) => ({
      name,
      color,
      values: list.map((b) => (b.average ? caloriesFrom(b.average)[key] : null)),
      words: (i: number) => {
        const a = list[i].average;
        return a ? `${name}: ${whole(a[key])} g, ${whole(caloriesFrom(a)[key])} kcal` : `${name}: –`;
      },
    });
    charts.push(
      stackedBars(macros, {
        labels: list.map((b) => shortDate(b.start)),
        // The same colors as the macro split: protein, carbs, fat.
        stacks: [part("Protein", "protein", 1), part("Carbs", "carbs", 2), part("Fat", "fat", 0)],
        line: { name: "Trend", values: list.map((b) => b.trend) },
        usual: avg?.calories ?? null,
        format: (v) => `${whole(v)} kcal`,
        heading: (i) => bucketTitle(list[i], by, now),
        footer: (i) => {
          const b = list[i];
          if (!b.average) return "Nothing logged";
          const days = by === "week" ? ` · ${b.logged} of ${b.days} days logged` : "";
          return `${whole(b.average.calories)} kcal${days}`;
        },
        faint: by === "day" && today >= 0 ? today : undefined,
      }),
    );
  }
  const weeks = buckets(meals, r.from, r.to, now, "week");
  const spend = element.querySelector<HTMLCanvasElement>("[data-chart='spend']");
  const past = weeks.filter((w) => w.cost.priced && w.end <= startOfDay(now));
  if (spend)
    charts.push(
      glanceBars(spend, {
        labels: weeks.map((w) => shortDate(w.start)),
        values: weeks.map((w) => (w.cost.priced ? w.cost.total : null)),
        format: (v) => `${v.toFixed(2)} ${currency}`,
        heading: (i) => `${bucketTitle(weeks[i], "week", now)}${weeks[i].cost.complete ? "" : ", some foods without a price"}`,
        color: 1,
        usual: past.length ? past.reduce((s, w) => s + w.cost.total, 0) / past.length : null,
      }),
    );
  return () => charts.forEach((c) => c.destroy());
}

/** Meals: a range of days, its figures and charts on top, then its meals by
 *  day, a page at a time. */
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
    range: { at: (m) => m.eatenAt },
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
    group: (m) => {
      const start = startOfDay(m.eatenAt);
      return { key: String(start), title: dayTitle(m.eatenAt, Date.now()), detail: dayText(m, byDay) };
    },
    empty: { title: "No meals yet", how: "Meals logged on the phone show up here after it syncs." },
    create: null,
  });
}
