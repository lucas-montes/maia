import { el } from "../lib/dom";
import type { ViewId } from "../lib/stores";
import type { ViewModule } from "../router";
import { fieldsHtml, showErrors, type Field } from "./form";
import { mountItemPage } from "./itemPage";
import { mountListPage } from "./listPage";
import { button, emptyList, facts, phoneNote, problem, section, stateLabel } from "./parts";

/* Every shared part on made-up data kept in memory. Development only: main.ts
   leaves it out of a build. Goes away with the redesign's last task. */

const wait = (): Promise<void> => new Promise((r) => setTimeout(r, 150));
const view = (id: string): ViewId => id as ViewId;

// ---- The parts on their own ----

function mountGallery(root: HTMLElement): () => void {
  const fields: Field[] = [
    { name: "name", label: "Name", value: "Corner Market" },
    { name: "price", label: "Price", unit: "EUR", type: "number", value: "4,2x" },
    { name: "kind", label: "Kind", type: "select", value: "b", options: [["a", "Bakery"], ["b", "Supermarket"]] },
    { name: "day", label: "Day", type: "date", value: "2026-12-09" },
  ];
  const row = (...parts: string[]): string => `<div class="ui-actions">${parts.join("")}</div>`;
  const page = el(`
    <div class="ui-page">
      <header class="ui-head"><h1>Parts</h1>${button({ label: "Show a drawer", action: "drawer" })}</header>
      <div class="ui-details">
        ${section("Try them", row(`<a class="link" href="#/partsLarge">Large items: 600 ingredients</a>`, `<a class="link" href="#/partsSmall">Small items: exchange rates</a>`))}
        ${section("Buttons", row(button({ label: "Save", kind: "main" }), button({ label: "Edit" }), button({ label: "Delete", kind: "danger" }), button({ label: "Not now", disabled: true })))}
        ${section("States", row(stateLabel("done", "Confirmed"), stateLabel("waiting", "To check"), stateLabel("failed", "Not read"), stateLabel("busy", "Reading")))}
        ${section("Managed on the phone", phoneNote)}
        ${section("Fields", `<div class="ui-form" data-slot="form">${fieldsHtml(fields)}</div>`)}
        ${section("Facts", facts([["Calories", "120 kcal"], ["Protein", "23 g"], ["Brand", null], ["Barcode", "8410000000000"]]), button({ label: "Add" }))}
        ${section("Empty list", emptyList("No stores yet", "Stores are added when you confirm a receipt, or by hand."))}
        ${section("Problem", problem("Could not load the stores: the server did not answer"))}
      </div>
    </div>`);
  root.replaceChildren(page);
  showErrors(page.querySelector("[data-slot='form']")!, { price: "Enter a number, such as 4.20" });
  (document.activeElement as HTMLElement | null)?.blur();
  page.addEventListener("click", (event) => {
    if ((event.target as HTMLElement).closest("[data-action='drawer']")) toggleDrawer();
  });
  return () => {};
}

/** A stand-in for the agent's drawer, to see pages beside it. */
export function toggleDrawer(): void {
  const open = document.getElementById("demo-drawer");
  if (open) return open.remove();
  const drawer = el(`<aside id="demo-drawer" style="width: 380px; padding: 1rem; border-left: 1px solid var(--p-hairline)">Room for the agent</aside>`);
  document.querySelector(".app-body")?.append(drawer);
}

// ---- Large items ----

interface Ingredient {
  id: string;
  name: string;
  store: string;
  kcal: number;
  protein: number;
  carbs: number;
  fat: number;
  notes: string | null;
}

const STORES = ["Corner Market", "Bakery", "Fishmonger"];
let ingredients: Ingredient[] = Array.from({ length: 600 }, (_, i) => ({
  id: `i${i}`,
  name: `${["Almonds", "Bread", "Crème fraîche", "Dates", "Eggs", "Figs"][i % 6]} ${i + 1}`,
  store: STORES[i % 3],
  kcal: 80 + ((i * 37) % 500),
  protein: (i * 7) % 30,
  carbs: (i * 11) % 70,
  fat: (i * 5) % 40,
  notes: i % 4 ? null : "Keep in the fridge",
}));

const large: ViewModule = {
  mount(root, item) {
    if (item !== null) {
      return mountItemPage<Ingredient>(root, item, {
        view: view("partsLarge"),
        list: "Ingredients",
        noun: "ingredient",
        load: async (id) => (await wait(), ingredients.find((x) => x.id === id) ?? null),
        title: (x) => x.name,
        details: (x) =>
          section("Per 100 g", facts([["Calories", `${x.kcal} kcal`], ["Protein", `${x.protein} g`], ["Carbs", `${x.carbs} g`], ["Fat", `${x.fat} g`]])) +
          section("About", facts([["Store", x.store], ["Notes", x.notes]])),
        form: {
          fields: (x) => [
            { name: "name", label: "Name", value: x?.name, required: true },
            { name: "store", label: "Store", type: "select", value: x?.store ?? STORES[0], options: STORES.map((s) => [s, s]) },
            { name: "kcal", label: "Calories", unit: "kcal per 100 g", type: "number", min: 0, value: x?.kcal, required: true },
            { name: "protein", label: "Protein", unit: "g per 100 g", type: "number", min: 0, value: x?.protein },
            { name: "carbs", label: "Carbs", unit: "g per 100 g", type: "number", min: 0, value: x?.carbs },
            { name: "fat", label: "Fat", unit: "g per 100 g", type: "number", min: 0, value: x?.fat },
            { name: "notes", label: "Notes", type: "textarea", value: x?.notes },
          ],
          save: async (v, x) => {
            await wait();
            if (v.name === "fail") throw new Error("the server did not answer (any name but “fail” works)");
            const saved = { protein: 0, carbs: 0, fat: 0, ...v, id: x?.id ?? `n${Date.now()}` } as unknown as Ingredient;
            ingredients = x ? ingredients.map((y) => (y.id === x.id ? saved : y)) : [saved, ...ingredients];
            return saved.id;
          },
          remove: {
            label: "Delete",
            consequence: () => "Its 3 prices go too. Past meals keep their numbers.",
            run: async (x) => {
              await wait();
              ingredients = ingredients.filter((y) => y.id !== x.id);
            },
          },
        },
      });
    }
    return mountListPage<Ingredient>(root, {
      view: view("partsLarge"),
      title: "Ingredients",
      noun: ["ingredient", "ingredients"],
      create: "New ingredient",
      id: (x) => x.id,
      load: async () => (await wait(), ingredients),
      text: (x) => `${x.name} ${x.store}`,
      filters: [{ name: "store", all: "All stores", options: () => STORES.map((s) => [s, s]), match: (x, s) => x.store === s }],
      empty: { title: "No ingredients yet", how: "Add one, or match a receipt." },
      columns: [
        { title: "Name", cell: (x) => x.name },
        { title: "Store", cell: (x) => x.store, hide: "medium" },
        { title: "kcal", cell: (x) => String(x.kcal), number: true },
        { title: "Protein", cell: (x) => String(x.protein), number: true, hide: "narrow" },
        { title: "Carbs", cell: (x) => String(x.carbs), number: true, hide: "narrow" },
        { title: "Fat", cell: (x) => String(x.fat), number: true, hide: "narrow" },
      ],
    });
  },
};

// ---- Small items ----

interface Rate {
  id: string;
  day: string;
  code: string;
  rate: number;
}

let rates: Rate[] = ["USD", "GBP", "CHF", "SEK"].map((code, i) => ({ id: code, day: `2026-12-0${9 - i}`, code, rate: [0.92, 1.17, 1.05, 0.09][i] }));

const small: ViewModule = {
  mount: (root) =>
    mountListPage<Rate>(root, {
      view: view("partsSmall"),
      title: "Exchange rates",
      noun: ["rate", "rates"],
      create: "New rate",
      id: (x) => x.id,
      load: async () => (await wait(), rates),
      text: (x) => `${x.code} ${x.day}`,
      empty: { title: "No rates yet", how: "The server fetches them once a transaction uses another currency." },
      columns: [
        { title: "Currency", cell: (x) => x.code, field: "code" },
        { title: "Day", cell: (x) => x.day, field: "day" },
        { title: "EUR for 1", cell: (x) => String(x.rate), number: true, field: "rate" },
      ],
      inPlace: {
        fields: (x) => [
          { name: "code", label: "Currency", value: x?.code, required: true, check: (t) => (/^[A-Z]{3}$/.test(t) ? null : "Use three capital letters, such as USD") },
          { name: "day", label: "Day", type: "date", value: x?.day ?? "2026-12-09", required: true },
          { name: "rate", label: "EUR for 1", type: "number", min: 0, value: x?.rate, required: true },
        ],
        create: async (v) => {
          await wait();
          rates = [{ ...(v as unknown as Rate), id: `r${Date.now()}` }, ...rates];
        },
        update: async (x, v) => {
          await wait();
          rates = rates.map((y) => (y.id === x.id ? { ...(v as unknown as Rate), id: x.id } : y));
        },
        remove: {
          consequence: (x) => `Transactions in ${x.code} keep the amount they were booked with.`,
          run: async (x) => {
            await wait();
            rates = rates.filter((y) => y.id !== x.id);
          },
        },
      },
    }),
};

export const demoRoutes: Record<string, ViewModule> = { parts: { mount: mountGallery }, partsLarge: large, partsSmall: small };
