import { formatAddress } from "../lib/address";
import { api, type Ingredient, type Recipe } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { costText } from "../lib/food";
import { parseNumber, type Values } from "../ui/form";
import { mountItemPage } from "../ui/itemPage";
import { listState } from "../ui/listState";
import { button, errorText, facts, notice, problem, section } from "../ui/parts";
import { pickOne } from "../ui/picker";
import { baseCurrency, grams, loadIngredients, loadRecipes, must, oneDecimal, shares, shortDate, whole } from "./foodData";

let currency = "EUR";

const PART_COLORS = ["var(--p-data-1)", "var(--p-data-2)", "var(--p-data-3)", "var(--p-data-4)", "var(--p-data-5)"];

const money = (n: number | null): string => (n === null ? "–" : n.toFixed(2));

function details(r: Recipe): string {
  const n = r.nutrition;
  const kcal = r.components.reduce((s, c) => s + (c.calories ?? 0), 0);
  const sum = (key: "protein" | "carbs" | "fat"): number => r.components.reduce((s, c) => s + (c[key] ?? 0), 0);
  // The largest parts by calories get a color each; the rest share a quiet one.
  const byCalories = [...r.components].sort((a, b) => (b.calories ?? 0) - (a.calories ?? 0));
  const color = (id: string): string => {
    const at = byCalories.findIndex((c) => c.ingredientId === id);
    return at >= 0 && at < PART_COLORS.length ? PART_COLORS[at] : "var(--p-muted)";
  };
  const cost = { total: r.cost ?? 0, priced: r.cost !== null, complete: r.costComplete };
  const rows = r.components
    .map(
      (c) => `<tr>
        <td><span class="food-dot" style="background: ${color(c.ingredientId)}"></span><a href="${escapeHtml(formatAddress({ view: "ingredients", item: c.ingredientId }))}">${escapeHtml(c.name)}</a></td>
        <td class="ui-number">${grams(c.amount)}</td>
        <td class="ui-number">${c.calories === undefined ? "–" : whole(c.calories)}</td>
        <td class="ui-number ui-hide-narrow"><span class="ui-note">${kcal > 0 && c.calories !== undefined ? `${Math.round((c.calories / kcal) * 100)}%` : ""}</span></td>
        <td class="ui-number ui-hide-narrow"><span class="ui-note">${oneDecimal(c.protein)}</span></td>
        <td class="ui-number ui-hide-medium"><span class="ui-note">${oneDecimal(c.carbs)}</span></td>
        <td class="ui-number ui-hide-medium"><span class="ui-note">${oneDecimal(c.fat)}</span></td>
        <td class="ui-number">${c.cost === null ? `<span class="ui-note" title="No price yet">–</span>` : money(c.cost)}</td>
      </tr>`,
    )
    .join("");
  const table = r.components.length
    ? `<table class="ui-table food-table">
        <thead><tr><th scope="col">Ingredient</th><th scope="col" class="ui-number">Amount</th><th scope="col" class="ui-number">kcal</th><th scope="col" class="ui-number ui-hide-narrow">Share</th><th scope="col" class="ui-number ui-hide-narrow">Protein</th><th scope="col" class="ui-number ui-hide-medium">Carbs</th><th scope="col" class="ui-number ui-hide-medium">Fat</th><th scope="col" class="ui-number">Cost, ${escapeHtml(currency)}</th></tr></thead>
        <tbody>${rows}</tbody>
        <tfoot><tr><td>Raw total</td><td class="ui-number">${grams(r.rawWeight)}</td><td class="ui-number">${whole(kcal)}</td><td class="ui-hide-narrow"></td><td class="ui-number ui-hide-narrow">${oneDecimal(sum("protein"))}</td><td class="ui-number ui-hide-medium">${oneDecimal(sum("carbs"))}</td><td class="ui-number ui-hide-medium">${oneDecimal(sum("fat"))}</td><td class="ui-number">${escapeHtml(costText(cost))}</td></tr></tfoot>
      </table>`
    : `<p class="ui-note">No ingredients yet. Press Edit to add them.</p>`;
  const split = shares(
    "Where the calories come from",
    byCalories.slice(0, PART_COLORS.length).map((c) => ({ name: c.name, value: c.calories ?? 0, color: color(c.ingredientId), words: kcal > 0 ? `${Math.round(((c.calories ?? 0) / kcal) * 100)}%` : "" })),
  );
  const per100 = r.costPer100g === null ? "–" : `${r.costComplete ? "" : "≥ "}${r.costPer100g.toFixed(2)} ${currency}`;
  return `<div class="food-page">
    ${r.archivedAt ? notice(`Archived on ${escapeHtml(shortDate(r.archivedAt))}: it can't be added to new meals. ${button({ label: "Restore", action: "restore" })}`) : ""}
    <div data-slot="problem"></div>
    <div class="food-two">
      <section class="food-about" aria-label="About the dish">
        ${section("Per 100 g, cooked", n ? facts([["Calories", `${whole(n.caloriesPer100g)} kcal`], ["Protein", `${n.proteinPer100g.toFixed(1)} g`], ["Carbs", `${n.carbsPer100g.toFixed(1)} g`], ["Fat", `${n.fatPer100g.toFixed(1)} g`], ["Cost", per100]]) : `<p class="ui-note">An ingredient in it is gone, so it can't be worked out.</p>`)}
        ${section("The whole batch", facts([["Raw weight", grams(r.rawWeight)], ["Cooked weight", r.cookedWeight ? grams(r.cookedWeight) : "Not weighed"], ["Calories", `${whole(kcal)} kcal`], ["Cost", r.cost === null ? "–" : `${costText(cost)} ${currency}`]]))}
        ${section("Eaten", facts([["Last 30 days", r.timesEaten30d ? `${r.timesEaten30d} times, ${grams(r.gramsEaten30d)}` : "Not eaten"], ["Last time", r.lastEaten ? shortDate(r.lastEaten) : "Never"]]))}
      </section>
      <div class="food-rest">
        ${split}
        ${section("Ingredients", table)}
        <p class="ui-note">A meal keeps the numbers it was logged with, so changing this recipe changes only meals logged after.${r.costComplete || r.cost === null ? "" : " ≥ means an ingredient has no price yet."}</p>
      </div>
    </div></div>`;
}

// ---- The form's ingredients ----

interface Part {
  id: string;
  name: string;
  amount: string;
}

function partRow(p: Part): string {
  return `<tr data-part="${escapeHtml(p.id)}">
    <td>${escapeHtml(p.name)}</td>
    <td class="ui-number"><input class="ui-field ui-field-number food-amount" type="text" inputmode="decimal" autocomplete="off" name="part:${escapeHtml(p.id)}" value="${escapeHtml(p.amount)}" aria-label="Amount of ${escapeHtml(p.name)}, g" /></td>
    <td><span class="ui-note">g</span></td>
    <td class="ui-row-actions"><div>${button({ label: "Remove", action: "drop-part", data: { part: p.id } })}</div></td>
  </tr>`;
}

/** The ingredients in the form, as typed. */
function partsOf(form: HTMLElement): Part[] {
  return [...form.querySelectorAll<HTMLTableRowElement>("tr[data-part]")].map((row) => ({
    id: row.dataset.part!,
    name: row.cells[0].textContent ?? "",
    amount: row.querySelector<HTMLInputElement>("input")?.value ?? "",
  }));
}

function rawTotal(parts: Part[]): number {
  return parts.reduce((s, p) => s + (parseNumber(p.amount) ?? 0), 0);
}

let editing: HTMLElement | null = null;

function onForm(form: HTMLElement, recipe: Recipe | null): void {
  editing = form;
  const parts: Part[] = (recipe?.components ?? []).map((c) => ({ id: c.ingredientId, name: c.name, amount: String(c.amount) }));
  const editor = document.createElement("section");
  editor.className = "ui-section food-parts";
  editor.innerHTML = `
    <header><h2>Ingredients, raw</h2></header>
    <table class="ui-table"><tbody>${parts.map(partRow).join("")}</tbody></table>
    <div class="food-parts-foot">${button({ label: "Add ingredient", action: "add-part" })}<span class="ui-note" data-slot="raw"></span></div>
    <span class="ui-error" data-slot="parts-error"></span>`;
  form.querySelector(".ui-form")?.after(editor);
  const body = editor.querySelector("tbody") as HTMLElement;
  const showTotal = (): void => {
    const all = partsOf(form);
    (editor.querySelector("[data-slot='raw']") as HTMLElement).textContent = all.length ? `Raw total ${grams(rawTotal(all))}` : "";
  };
  showTotal();
  let ingredients: Promise<Ingredient[]> | null = null;
  editor.addEventListener("input", showTotal);
  editor.addEventListener("click", async (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-action]");
    if (target?.dataset.action === "drop-part") {
      target.closest("tr")?.remove();
      showTotal();
      editor.querySelector<HTMLElement>("[data-action='add-part']")?.focus();
    } else if (target?.dataset.action === "add-part") {
      ingredients ??= loadIngredients().catch((e) => {
        ingredients = null;
        throw e;
      });
      let all: Ingredient[];
      try {
        all = (await ingredients).filter((i) => !i.is_archived);
      } catch (e) {
        (editor.querySelector("[data-slot='parts-error']") as HTMLElement).textContent = `Could not load the ingredients: ${errorText(e)}`;
        return;
      }
      const used = new Set(partsOf(form).map((p) => p.id));
      const picked = await pickOne(
        "Add an ingredient",
        "It goes in with 100 g; change the amount after.",
        (search) =>
          all
            .filter((i) => !used.has(i.id) && (!search || `${i.name} ${i.brand ?? ""}`.toLowerCase().includes(search.toLowerCase())))
            .slice(0, 50)
            .map((i) => ({ id: i.id, title: i.name, detail: i.brand ?? "", side: `${whole(i.calories_per100g)} kcal / 100 g` })),
        "No ingredient matches. Make it on the Ingredients page first.",
      );
      if (!picked) return;
      const chosen = all.find((i) => i.id === picked.id);
      if (!chosen) return;
      body.insertAdjacentHTML("beforeend", partRow({ id: chosen.id, name: chosen.name, amount: "100" }));
      showTotal();
      const input = body.querySelector<HTMLInputElement>(`tr[data-part='${CSS.escape(chosen.id)}'] input`);
      input?.focus();
      input?.select();
    }
  });
}

async function save(values: Values, recipe: Recipe | null): Promise<string> {
  const form = editing;
  const parts = form ? partsOf(form) : [];
  const error = form?.querySelector<HTMLElement>("[data-slot='parts-error']");
  if (error) error.textContent = "";
  const fail = (message: string): never => {
    if (error) error.textContent = message;
    throw new Error(message);
  };
  if (!parts.length) fail("Add at least one ingredient.");
  const components = parts.map((p) => {
    const amount = parseNumber(p.amount);
    if (amount === null || amount <= 0) fail(`Enter how many grams of ${p.name}, more than 0.`);
    return { ingredientId: p.id, amount: amount as number };
  });
  const cookedWeight = (values.cookedWeight as number | null) ?? rawTotal(parts);
  const name = String(values.name);
  if (recipe) {
    must(await api.updateFood({ id: recipe.id, name, components, cookedWeight }), "answer");
    return recipe.id;
  }
  return must<{ id: string }>(await api.createFood({ name, components, cookedWeight }), "answer").id;
}

/** One recipe: per 100 g, the batch and when it was eaten beside its
 *  ingredients. Edit turns it into the form. */
export function mountRecipe(root: HTMLElement, id: string): () => void {
  return mountItemPage<Recipe>(root, id, {
    view: "foods",
    list: "Recipes",
    noun: "recipe",
    load: async (wanted) => {
      currency = await baseCurrency();
      // Fresh each time: the costs and what was eaten change with every meal.
      const rows = await loadRecipes();
      const state = listState<Recipe>("foods");
      if (state.rows) state.rows = rows;
      return rows.find((r) => r.id === wanted) ?? null;
    },
    title: (r) => r.name,
    details,
    onDetails: (element, r, reload) => {
      const onClick = async (event: Event): Promise<void> => {
        if (!(event.target as HTMLElement).closest("[data-action='restore']")) return;
        try {
          must(await api.restoreFood(r.id), "answer");
          await reload();
        } catch (e) {
          (element.querySelector("[data-slot='problem']") as HTMLElement).innerHTML = problem(`Not restored: ${errorText(e)}`);
        }
      };
      element.addEventListener("click", onClick);
      return () => element.removeEventListener("click", onClick);
    },
    form: {
      fields: (r) => [
        { name: "name", label: "Name", value: r?.name ?? "", required: true },
        {
          name: "cookedWeight",
          label: "Cooked weight",
          unit: "g",
          type: "number",
          min: 0.1,
          value: r?.cookedWeight ?? "",
          hint: "Weigh the dish after cooking, without the pot. Empty: the raw total, for a dish that is not cooked.",
        },
      ],
      save,
      onForm,
      remove: {
        label: "Archive",
        when: (r) => !r.archivedAt,
        consequence: () => "An archived recipe can't be added to new meals. Past meals keep their numbers, and it can be restored.",
        run: async (r) => must(await api.archiveFood(r.id), "answer"),
      },
    },
  });
}
