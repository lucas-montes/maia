import { formatAddress } from "../lib/address";
import type { Meal, MealFood } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { costText, mealCost, mealMacros } from "../lib/food";
import { listState } from "../ui/listState";
import { mountItemPage } from "../ui/itemPage";
import { section } from "../ui/parts";
import { baseCurrency, costCell, figures, grams, loadMeals, macroSplit, mealName, oneDecimal, shortDate, timeOf, whole } from "./foodData";

let currency = "EUR";

function foodRow(f: MealFood, total: number): string {
  const href = formatAddress({ view: f.kind === "recipe" ? "foods" : "ingredients", item: f.itemId });
  const share = total > 0 ? (f.calories / total) * 100 : 0;
  return `<tr>
    <td>${f.name ? `<a href="${escapeHtml(href)}">${escapeHtml(f.name)}</a>` : `<span class="ui-note">A deleted food</span>`}</td>
    <td class="ui-hide-narrow"><span class="ui-note">${f.kind === "recipe" ? "Recipe" : "Ingredient"}</span></td>
    <td class="ui-number">${grams(f.amount)}</td>
    <td class="ui-hide-medium"><span class="food-share" style="--share: ${share.toFixed(1)}%" title="${Math.round(share)}% of the calories"></span></td>
    <td class="ui-number">${whole(f.calories)}</td>
    <td class="ui-number ui-hide-narrow"><span class="ui-note">${oneDecimal(f.protein)}</span></td>
    <td class="ui-number ui-hide-narrow"><span class="ui-note">${oneDecimal(f.carbs)}</span></td>
    <td class="ui-number ui-hide-narrow"><span class="ui-note">${oneDecimal(f.fat)}</span></td>
    <td class="ui-number">${costCell({ total: f.cost ?? 0, priced: f.cost !== null, complete: f.cost !== null && f.costComplete })}</td>
  </tr>`;
}

function details(m: Meal): string {
  const t = mealMacros(m);
  const cost = mealCost(m);
  const amount = m.foods.reduce((s, f) => s + f.amount, 0);
  const table = m.foods.length
    ? `<table class="ui-table food-table">
        <thead><tr><th scope="col">Food</th><th scope="col" class="ui-hide-narrow">Kind</th><th scope="col" class="ui-number">Amount</th><th scope="col" class="ui-hide-medium">Share of kcal</th><th scope="col" class="ui-number">kcal</th><th scope="col" class="ui-number ui-hide-narrow">Protein</th><th scope="col" class="ui-number ui-hide-narrow">Carbs</th><th scope="col" class="ui-number ui-hide-narrow">Fat</th><th scope="col" class="ui-number">Cost, ${escapeHtml(currency)}</th></tr></thead>
        <tbody>${m.foods.map((f) => foodRow(f, t.calories)).join("")}</tbody>
        <tfoot><tr><td>Total</td><td class="ui-hide-narrow"></td><td class="ui-number">${grams(amount)}</td><td class="ui-hide-medium"></td><td class="ui-number">${whole(t.calories)}</td><td class="ui-number ui-hide-narrow">${oneDecimal(t.protein)}</td><td class="ui-number ui-hide-narrow">${oneDecimal(t.carbs)}</td><td class="ui-number ui-hide-narrow">${oneDecimal(t.fat)}</td><td class="ui-number">${escapeHtml(costText(cost))}</td></tr></tfoot>
      </table>`
    : `<p class="ui-note">Nothing was logged in this meal.</p>`;
  return `<div class="food-page">
    ${figures([
      [`Eaten at ${timeOf(m.eatenAt)}`, whole(t.calories), "kcal"],
      ["Protein", whole(t.protein), "g"],
      ["Carbs", whole(t.carbs), "g"],
      ["Fat", whole(t.fat), "g"],
      ["Cost", costText(cost), cost.priced ? currency : ""],
    ])}
    ${macroSplit(t)}
    ${section("Foods", table)}
    <p class="ui-note">The numbers are kept as they were when the meal was logged, so changing a recipe or an ingredient later does not change this meal.${cost.priced && !cost.complete ? " ≥ means some foods have no price yet." : ""}</p></div>`;
}

/** One meal: its totals and the foods in it. Meals are logged on the phone. */
export function mountMeal(root: HTMLElement, id: string): () => void {
  return mountItemPage<Meal>(root, id, {
    view: "meals",
    list: "Meals",
    noun: "meal",
    load: async (wanted) => {
      currency = await baseCurrency();
      // The list's rows are there when the meal was opened from it.
      const rows = (listState<Meal>("meals").rows ?? (await loadMeals())) as Meal[];
      return rows.find((m) => m.id === wanted) ?? null;
    },
    title: (m) => `${mealName(m)}, ${new Date(m.eatenAt).toLocaleDateString(undefined, { weekday: "short" })} ${shortDate(m.eatenAt)}`,
    details,
    form: null,
  });
}
