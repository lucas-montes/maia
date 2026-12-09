import type { Recipe } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { mountListPage } from "../ui/listPage";
import { stateLabel } from "../ui/parts";
import { costCell, loadRecipes, oneDecimal, shortDate, whole } from "./foodData";
import { mountRecipe } from "./food";

export const recipeCost = (r: Recipe) => ({ total: r.costPer100g ?? 0, priced: r.costPer100g !== null, complete: r.costComplete });

/** Recipes: what each finished dish has per 100 g and costs, a page at a time. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountRecipe(root, item);
  return mountListPage<Recipe>(root, {
    view: "foods",
    title: "Recipes",
    noun: ["recipe", "recipes"],
    id: (r) => r.id,
    load: loadRecipes,
    text: (r) => [r.name, ...r.components.map((c) => c.name)].join(" "),
    columns: [
      {
        title: "Recipe",
        sort: (r) => r.name,
        cell: (r) =>
          `<span class="food-two-lines">${escapeHtml(r.name)}${r.archivedAt ? ` ${stateLabel("waiting", "Archived")}` : ""}<small>${escapeHtml(r.components.map((c) => c.name).join(", ") || "No ingredients yet")}</small></span>`,
      },
      { title: "kcal", sort: (r) => r.nutrition?.caloriesPer100g, cell: (r) => (r.nutrition ? whole(r.nutrition.caloriesPer100g) : `<span class="ui-note" title="An ingredient in it is gone">–</span>`), number: true },
      { title: "Protein", sort: (r) => r.nutrition?.proteinPer100g, cell: (r) => `<span class="ui-note">${oneDecimal(r.nutrition?.proteinPer100g)}</span>`, number: true, hide: "narrow" },
      { title: "Carbs", sort: (r) => r.nutrition?.carbsPer100g, cell: (r) => `<span class="ui-note">${oneDecimal(r.nutrition?.carbsPer100g)}</span>`, number: true, hide: "medium" },
      { title: "Fat", sort: (r) => r.nutrition?.fatPer100g, cell: (r) => `<span class="ui-note">${oneDecimal(r.nutrition?.fatPer100g)}</span>`, number: true, hide: "medium" },
      { title: "Makes", sort: (r) => r.batchWeight, cell: (r) => `<span class="ui-note">${whole(r.batchWeight)} g</span>`, number: true, hide: "narrow" },
      { title: `Cost / 100 g`, sort: (r) => r.costPer100g, cell: (r) => costCell(recipeCost(r)), number: true },
      { title: "Last eaten", sort: (r) => r.lastEaten, cell: (r) => `<span class="ui-note">${r.lastEaten ? escapeHtml(shortDate(r.lastEaten)) : "Never"}</span>`, number: true, hide: "narrow" },
    ],
    filters: [
      {
        name: "state",
        all: "In use and archived",
        options: () => [
          ["active", "In use"],
          ["archived", "Archived"],
        ],
        match: (r, value) => (value === "archived") === Boolean(r.archivedAt),
      },
    ],
    initialFilters: { state: "active" },
    countNote: (rows) => {
      const archived = rows.filter((r) => r.archivedAt).length;
      return archived ? `${archived.toLocaleString()} archived` : "";
    },
    empty: { title: "No recipes yet", how: "A recipe is a dish made of ingredients, logged in one go. Make one with New recipe." },
    create: "New recipe",
  });
}

