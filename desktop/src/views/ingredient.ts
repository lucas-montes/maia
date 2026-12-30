import { formatAddress, goTo, NEW_ITEM } from "../lib/address";
import { api, type Ingredient, type IngredientPrice, type Recipe } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { cheapestSince, DAY_MS, latestPrice, per100g, priceChange, priceHistory } from "../lib/food";
import { guardForm, mayLeave } from "../lib/leave";
import { toast } from "../lib/overlay";
import { draftValues, type Suggestion } from "../lib/suggestions";
import { datedLine, type DrawnChart } from "../ui/chart";
import { cellField, rawValues, readValues, showErrors, type Field, type Values } from "../ui/form";
import { mountItemPage } from "../ui/itemPage";
import { pageOf } from "../ui/listState";
import { pagerHtml, wirePager } from "../ui/pager";
import { button, errorText, facts, section } from "../ui/parts";
import { showSort, sortButton, sortRows, wireSort, type SortKey } from "../ui/sort";
import { figures, grams, loadIngredients, loadRecipes, loadStores, must, oneDecimal, shortDate, type StoreRow } from "./foodData";

/** An ingredient with what its page shows around it. */
interface Page {
  ingredient: Ingredient;
  stores: StoreRow[];
  recipes: Recipe[];
  /** Grams eaten in the last 30 days; null when it could not be read. */
  eaten: number | null;
}

const PRICES_PAGE = 10;
const NEW_STORE = "__new";

const storeName = (p: Page, id: string): string => p.stores.find((s) => s.id === id)?.name ?? "A deleted store";
const today = (): string => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

function priceRow(p: Page, price: IngredientPrice): string {
  const each = per100g(price);
  const from = price.receiptId
    ? `<a href="${escapeHtml(formatAddress({ view: "receipts", item: price.receiptId }))}">Receipt</a>`
    : price.sourceUrl
      ? `<a href="${escapeHtml(price.sourceUrl)}" target="_blank" rel="noreferrer">Link</a>`
      : `<span class="ui-note">By hand</span>`;
  return `<tr>
    <td>${escapeHtml(shortDate(price.recordedAt))}</td>
    <td>${escapeHtml(storeName(p, price.storeId))}</td>
    <td class="ui-number">${price.price.toFixed(2)}</td>
    <td class="ui-hide-narrow"><span class="ui-note">${escapeHtml(price.currencyCode)}</span></td>
    <td class="ui-number ui-hide-narrow"><span class="ui-note">${price.packageGrams ? grams(price.packageGrams) : "–"}</span></td>
    <td class="ui-number">${each === null ? `<span class="ui-note" title="No package weight">–</span>` : each.toFixed(2)}</td>
    <td class="ui-hide-medium">${from}</td>
    <td class="ui-row-actions"></td>
  </tr>`;
}

/** The prices table's order, kept while the app runs; newest first when none. */
let pricesSort = "";
const PRICE_SORTS = (p: Page): ((x: IngredientPrice) => SortKey)[] => [
  (x) => x.recordedAt,
  (x) => storeName(p, x.storeId),
  (x) => x.price,
  (x) => x.currencyCode,
  (x) => x.packageGrams,
  (x) => per100g(x),
  (x) => (x.receiptId ? "Receipt" : x.sourceUrl ? "Link" : "By hand"),
];

function pricesTable(p: Page, page: number): string {
  const sorts = PRICE_SORTS(p);
  const sorted = sortRows(
    [...p.ingredient.prices].sort((a, b) => b.recordedAt - a.recordedAt),
    pricesSort,
    (column) => sorts[Number(column)],
  );
  const shown = pageOf(sorted, page, PRICES_PAGE);
  return `
    <table class="ui-table food-prices">
      <thead><tr><th scope="col">${sortButton("0", "Date")}</th><th scope="col">${sortButton("1", "Store")}</th><th scope="col" class="ui-number">${sortButton("2", "Price")}</th><th scope="col" class="ui-hide-narrow">${sortButton("3", "Currency")}</th><th scope="col" class="ui-number ui-hide-narrow">${sortButton("4", "Package")}</th><th scope="col" class="ui-number">${sortButton("5", "Per 100 g")}</th><th scope="col" class="ui-hide-medium">${sortButton("6", "From")}</th><th class="ui-row-actions"><span class="sr-only">Actions</span></th></tr></thead>
      <tbody>${shown.shown.map((price) => priceRow(p, price)).join("")}</tbody>
    </table>
    ${sorted.length ? "" : `<p class="ui-note" data-slot="no-prices">No prices yet. Add one, or confirm a receipt that has it.</p>`}
    <div data-slot="prices-pager">${pagerHtml(shown.page, shown.pages, sorted.length, PRICES_PAGE)}</div>`;
}

function details(p: Page): string {
  const i = p.ingredient;
  const now = Date.now();
  const latest = latestPrice(i.prices);
  const cheap = cheapestSince(i.prices, now - 90 * DAY_MS);
  const change = priceChange(i.prices, now - 365 * DAY_MS);
  const usedIn = p.recipes.filter((r) => !r.archivedAt && r.components.some((c) => c.ingredientId === i.id));
  const recipeLinks = usedIn.map((r) => `<a href="${escapeHtml(formatAddress({ view: "foods", item: r.id }))}">${escapeHtml(r.name)}</a>`).join(", ");
  const history = priceHistory(i.prices, now - 365 * DAY_MS);
  const per100 = (n: number | null, unit: string): string => (n === null ? "–" : `${oneDecimal(n)} ${unit}`);
  return `<div class="food-page">
    <div class="food-two">
      <section class="food-about" aria-label="About the ingredient">
        ${section(
          "Per 100 g",
          facts([
            ["Calories", `${Math.round(i.calories_per100g)} kcal`],
            ["Protein", per100(i.protein_per100g, "g")],
            ["Carbs", per100(i.carbs_per100g, "g")],
            ["Fat", per100(i.fat_per100g, "g")],
            ["Fiber", per100(i.fiber_per100g, "g")],
            ["Sugar", per100(i.sugar_per100g, "g")],
            ["Sodium", i.sodium_per100g === null ? "–" : `${i.sodium_per100g} g`],
          ]),
        )}
        ${i.brand || i.barcode || i.pictures.length ? section("Product", facts([["Brand", i.brand], ["Barcode", i.barcode], ["Pictures", i.pictures.length ? `${i.pictures.length}, taken on the phone` : null]])) : ""}
        ${section(
          "Used in",
          `<dl class="ui-facts"><dt>Recipes</dt><dd>${recipeLinks || "None"}</dd><dt>Eaten</dt><dd>${p.eaten === null ? "–" : p.eaten > 0 ? `${grams(p.eaten)} in 30 days` : "Not in 30 days"}</dd></dl>`,
        )}
      </section>
      <div class="food-rest">
        ${
          latest
            ? figures([
                [`Latest, ${shortDate(latest.recordedAt)} at ${storeName(p, latest.storeId)}`, latest.per100g.toFixed(2), `${latest.currencyCode} / 100 g`],
                [`Cheapest in 3 months`, cheap ? cheap.per100g.toFixed(2) : "–", cheap ? storeName(p, cheap.storeId) : ""],
                ["In 12 months", change === null ? "–" : `${change >= 0 ? "+" : "−"}${Math.abs(Math.round(change * 100))}%`],
              ])
            : ""
        }
        ${history.length >= 2 ? `<div><small class="ui-note">Price per 100 g, last 12 months</small><div class="ui-chart food-price-chart"><canvas role="img" aria-label="Price per 100 g over the last 12 months, from ${history[0].value.toFixed(2)} to ${history[history.length - 1].value.toFixed(2)}"></canvas></div></div>` : ""}
        ${section("Prices", `<div data-slot="prices">${pricesTable(p, 0)}</div><span class="ui-error" data-slot="price-problem"></span>`, button({ label: "Add price", action: "add-price" }))}
      </div>
    </div></div>`;
}

// ---- A price, added in its own row ----

function priceFields(p: Page): Field[] {
  const latest = latestPrice(p.ingredient.prices) ?? p.ingredient.prices[0];
  return [
    { name: "date", label: "Date", type: "date", value: today(), required: true },
    {
      name: "store",
      label: "Store",
      type: "select",
      required: true,
      value: latest?.storeId ?? "",
      options: [["", "Choose a store"], ...p.stores.map((s): [string, string] => [s.id, s.name]), [NEW_STORE, "New store…"]],
    },
    { name: "price", label: "Price", type: "number", min: 0.01, required: true },
    { name: "currency", label: "Currency", value: latest?.currencyCode ?? "EUR", required: true, check: (t) => (/^[A-Za-z]{3}$/.test(t) ? null : "Three letters, such as EUR") },
    { name: "packageGrams", label: "Package", unit: "g", type: "number", min: 0.1, placeholder: "g" },
    { name: "sourceUrl", label: "Link", placeholder: "Optional", check: (t) => (/^https?:\/\/\S+$/.test(t) ? null : "A web address, starting with https://") },
  ];
}

/** Opens the new price's row at the top of the table; resolves when it closes. */
function addPrice(container: HTMLElement, p: Page, saved: () => Promise<void>): void {
  const body = container.querySelector("[data-slot='prices'] tbody") as HTMLElement | null;
  if (!body || body.querySelector(".ui-editing")) return;
  container.querySelector("[data-slot='no-prices']")?.remove();
  const fields = priceFields(p);
  const cell = (name: string, extra = ""): string => `<td${extra}>${cellField(fields.find((f) => f.name === name)!)}</td>`;
  const rows = el(`<table><tbody>
    <tr class="ui-editing">
      ${cell("date")}
      <td>${cellField(fields.find((f) => f.name === "store")!)}<input class="ui-field food-new-store" name="newStore" type="text" autocomplete="off" placeholder="The new store's name" aria-label="The new store's name" hidden /></td>
      ${cell("price", ` class="ui-number"`)}
      ${cell("currency", ` class="ui-hide-narrow"`)}
      ${cell("packageGrams", ` class="ui-number ui-hide-narrow"`)}
      <td class="ui-number" data-slot="each"><span class="ui-note">–</span></td>
      ${cell("sourceUrl", ` class="ui-hide-medium"`)}
      <td class="ui-row-actions"><div>${button({ label: "Cancel", action: "cancel-price" })}${button({ label: "Save", kind: "main", action: "save-price" })}</div></td>
    </tr>
    <tr class="ui-editing-errors"><td colspan="8"></td></tr></tbody></table>`).querySelector("tbody") as HTMLElement;
  const [line, errors] = [...rows.children] as HTMLElement[];
  body.prepend(line, errors);
  const newStore = line.querySelector<HTMLInputElement>("[name='newStore']")!;
  const before = JSON.stringify(rawValues(line));
  const release = guardForm(() => JSON.stringify(rawValues(line)) !== before);
  let busy = false;

  const close = (): void => {
    release();
    line.remove();
    errors.remove();
    document.removeEventListener("keydown", onKey, true);
  };
  const each = (): void => {
    const raw = rawValues(line);
    const price = Number(raw.price.replace(",", "."));
    const g = Number(raw.packageGrams.replace(",", "."));
    (line.querySelector("[data-slot='each']") as HTMLElement).innerHTML = price > 0 && g > 0 ? ((price / g) * 100).toFixed(2) : `<span class="ui-note">–</span>`;
  };
  const save = async (): Promise<void> => {
    if (busy) return;
    const result = readValues(fields, rawValues(line));
    const wrong: Record<string, string> = "errors" in result ? { ...result.errors } : {};
    const values: Values = "values" in result ? result.values : {};
    if (rawValues(line).store === NEW_STORE && !newStore.value.trim()) wrong.store = "Name the new store";
    showErrors(line, wrong);
    const cellText = errors.firstElementChild as HTMLElement;
    cellText.textContent = fields.filter((f) => f.name in wrong).map((f) => `${f.label}: ${wrong[f.name]}`).join(" · ");
    if (Object.keys(wrong).length) return;
    busy = true;
    const button = line.querySelector<HTMLButtonElement>("[data-action='save-price']")!;
    button.disabled = true;
    try {
      let storeId = String(values.store);
      if (storeId === NEW_STORE) storeId = must<{ id: string }>(await api.createStore({ name: newStore.value.trim() }), "store").id;
      const date = String(values.date);
      // Noon, so the day is the same in every time zone near this one.
      const recordedAt = new Date(`${date}T12:00:00`).getTime();
      must(
        await api.addIngredientPrice({
          ingredientId: p.ingredient.id,
          storeId,
          price: values.price as number,
          currencyCode: String(values.currency).toUpperCase(),
          packageGrams: (values.packageGrams as number | null) ?? null,
          recordedAt,
          sourceUrl: (values.sourceUrl as string | null) ?? null,
        }),
        "answer",
      );
      close();
      await saved();
    } catch (e) {
      busy = false;
      button.disabled = false;
      cellText.textContent = `Not saved: ${errorText(e)}`;
    }
  };
  const cancel = async (ask: boolean): Promise<void> => {
    if (busy || (ask && !(await mayLeave()))) return;
    close();
  };
  function onKey(event: KeyboardEvent): void {
    if (!line.contains(event.target as Node)) return;
    if (event.key === "Enter" && !(event.target as HTMLElement).closest("button, select")) {
      event.preventDefault();
      void save();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      void cancel(true);
    }
  }
  document.addEventListener("keydown", onKey, true);
  line.addEventListener("input", each);
  line.addEventListener("change", () => {
    const wantsNew = rawValues(line).store === NEW_STORE;
    newStore.hidden = !wantsNew;
    if (wantsNew) newStore.focus();
  });
  line.addEventListener("click", (event) => {
    const action = (event.target as HTMLElement).closest<HTMLElement>("[data-action]")?.dataset.action;
    if (action === "save-price") void save();
    else if (action === "cancel-price") void cancel(false);
  });
  line.querySelector<HTMLElement>("[name='price']")?.focus();
}

// ---- The form ----

function fields(p: Page | null): Field[] {
  const i = p?.ingredient;
  const n = (v: number | null | undefined): number | string => (v === null || v === undefined ? "" : v);
  return [
    { name: "name", label: "Name", value: i?.name ?? "", required: true },
    { name: "brand", label: "Brand", value: i?.brand ?? "" },
    { name: "barcode", label: "Barcode", value: i?.barcode ?? "" },
    { name: "calories", label: "Calories", unit: "kcal per 100 g", type: "number", min: 0, required: true, value: n(i?.calories_per100g) },
    { name: "protein", label: "Protein", unit: "g per 100 g", type: "number", min: 0, value: n(i?.protein_per100g) },
    { name: "carbs", label: "Carbs", unit: "g per 100 g", type: "number", min: 0, value: n(i?.carbs_per100g) },
    { name: "fat", label: "Fat", unit: "g per 100 g", type: "number", min: 0, value: n(i?.fat_per100g) },
    { name: "fiber", label: "Fiber", unit: "g per 100 g", type: "number", min: 0, value: n(i?.fiber_per100g) },
    { name: "sugar", label: "Sugar", unit: "g per 100 g", type: "number", min: 0, value: n(i?.sugar_per100g) },
    { name: "sodium", label: "Sodium", unit: "g per 100 g", type: "number", min: 0, value: n(i?.sodium_per100g) },
  ];
}

async function save(v: Values, p: Page | null): Promise<string> {
  const num = (key: string): number | null => (v[key] as number | null) ?? null;
  const text = (key: string): string | null => (v[key] as string | null) ?? null;
  const common = {
    name: String(v.name),
    caloriesPer100g: num("calories") ?? 0,
    proteinPer100g: num("protein") ?? 0,
    carbsPer100g: num("carbs") ?? 0,
    fatPer100g: num("fat") ?? 0,
    fiberPer100g: num("fiber"),
    sugarPer100g: num("sugar"),
    sodiumPer100g: num("sodium"),
    brand: text("brand"),
    barcode: text("barcode"),
  };
  if (p) {
    must(await api.updateIngredient({ id: p.ingredient.id, ...common }), "answer");
    return p.ingredient.id;
  }
  return must<{ id: string }>(await api.createIngredient(common), "answer").id;
}

// ---- A new ingredient for a suggestion ----

/** A product's "new ingredient" suggestion being made: the form opens filled
 *  from it, and saving it accepts the suggestion with the ingredient made,
 *  which links the product. Taken by the next "new" form. */
let makingFor: { id: string; about: string; values: Values } | null = null;

/** Opens the new ingredient form for [s], filled from it and its draft. */
export function newIngredientFor(s: Suggestion): void {
  makingFor = { id: s.id, about: s.targetLabel ?? "the product", values: draftValues(s) };
  goTo("ingredients", NEW_ITEM);
}

/** [fields] with what [values] has filled in. */
function filled(list: Field[], values: Values): Field[] {
  return list.map((f) => (values[f.name] === null || values[f.name] === undefined ? f : { ...f, value: values[f.name] as string | number }));
}

/** Accepts the suggestion with the ingredient made. Not thrown: the
 *  ingredient is made either way, and saving again would make another. */
async function acceptMade(making: { id: string; about: string }, ingredientId: string): Promise<void> {
  try {
    const res = await api.matchingRequest<unknown>("POST", `/suggestions/${encodeURIComponent(making.id)}/accept`, { ingredientId });
    if (!res.success) throw new Error(res.error ?? "no answer");
    toast(`Made and linked to ${making.about}`, "ok");
  } catch (e) {
    toast(`Made, but not linked to ${making.about}: ${errorText(e)}`, "err");
  }
}

/** One ingredient: what it has per 100 g and where it is used, beside its
 *  prices, which are added in their own row. Edit turns it into the form. */
export function mountIngredient(root: HTMLElement, id: string): () => void {
  const making = id === NEW_ITEM ? makingFor : null;
  makingFor = null;
  return mountItemPage<Page>(root, id, {
    view: "ingredients",
    list: "Ingredients",
    noun: "ingredient",
    load: async (wanted) => {
      const now = Date.now();
      const [all, stores, recipes, eaten] = await Promise.all([
        loadIngredients(),
        loadStores().catch(() => []),
        loadRecipes().catch(() => []),
        api.ingredientGramsEaten({ id: wanted, sinceMs: now - 30 * DAY_MS, untilMs: now }).then((r) => (r.success ? (r.data ?? 0) : null)).catch(() => null),
      ]);
      const ingredient = all.find((i) => i.id === wanted);
      return ingredient ? { ingredient, stores, recipes, eaten } : null;
    },
    title: (p) => p.ingredient.name,
    history: () => ({ table: "ingredients", id }),
    details,
    onDetails: (element, p, reload) => {
      let chart: DrawnChart | null = null;
      const canvas = element.querySelector<HTMLCanvasElement>(".food-price-chart canvas");
      const now = Date.now();
      const from = now - 365 * DAY_MS;
      const history = priceHistory(p.ingredient.prices, from);
      if (canvas && history.length >= 2)
        chart = datedLine(canvas, {
          points: history.map((h) => ({ date: h.date, value: h.value, words: `${h.value.toFixed(2)} per 100 g at ${storeName(p, h.storeId)}` })),
          from,
          to: now,
          format: (v) => v.toFixed(2),
        });
      let page = 0;
      const prices = element.querySelector("[data-slot='prices']") as HTMLElement;
      const draw = (to: number): void => {
        page = to;
        prices.innerHTML = pricesTable(p, to);
        showSort(prices, pricesSort);
      };
      // While a price is being added, its row stays where it is: the order waits.
      wireSort(
        prices,
        () => pricesSort,
        (sort) => {
          if (prices.querySelector(".ui-editing")) return showSort(prices, pricesSort);
          pricesSort = sort;
          draw(0);
        },
      );
      const onClick = (event: Event): void => {
        const target = (event.target as HTMLElement).closest<HTMLElement>("[data-action]");
        if (target?.dataset.action === "add-price") {
          if (page !== 0) draw(0);
          addPrice(element, p, reload);
        }
      };
      element.addEventListener("click", onClick);
      const unwire = wirePager(element, {
        pages: () => Math.max(1, Math.ceil(p.ingredient.prices.length / PRICES_PAGE)),
        turn: (to) => {
          // A price being added stays where it is until it is saved or cancelled.
          if (element.querySelector(".ui-editing")) return;
          draw(to);
        },
      });
      return () => {
        chart?.destroy();
        unwire();
        element.removeEventListener("click", onClick);
      };
    },
    form: {
      fields: (p) => (making && !p ? filled(fields(null), making.values) : fields(p)),
      save: async (v, p) => {
        const saved = await save(v, p);
        if (making && !p) await acceptMade(making, saved);
        return saved;
      },
    },
  });
}
