import { formatAddress, goTo } from "../lib/address";
import { api, type ProductPage } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { confirmDialog, toast } from "../lib/overlay";
import { categoryWords, changedFields, factValue, fieldWords, productState, sourceWords } from "../lib/products";
import type { Field, Values } from "../ui/form";
import { mountItemPage } from "../ui/itemPage";
import { matches } from "../ui/listState";
import { askFields, pickOne } from "../ui/picker";
import { button, facts, section, stateLabel, type ButtonSpec } from "../ui/parts";
import { must, shortDate } from "./foodData";
import { loadProducts } from "./products";
import { loadIngredients } from "./receipts/pickers";

const path = (id: string, rest = ""): string => `/products/${encodeURIComponent(id)}${rest}`;

/** What Open Food Facts said in this session, by product, for a new ingredient. */
const drafts = new Map<string, NonNullable<ProductPage["draft"]>>();

function actions(p: ProductPage): ButtonSpec[] {
  const r = p.product;
  return [
    { label: "Look up barcode", action: "lookup", hint: "Ask Open Food Facts about the barcode (you type one in if the product has none). Its name, brand and barcode are kept, marked as from Open Food Facts; the nutrition is offered for a new ingredient." },
    r.ingredientId
      ? { label: "Change ingredient", action: "link", hint: "Say it is another ingredient. The prices its lines recorded move to that one." }
      : { label: "Choose ingredient", action: "link", hint: "Say which ingredient this is. Every line it was seen on is priced, confirmed receipts too, and later receipts are priced by themselves." },
    ...(r.ingredientId ? [] : [{ label: "New ingredient", action: "new-ingredient", hint: "It is not among your ingredients: create it (from Open Food Facts' nutrition after a lookup), then link it." }]),
    ...(r.ingredientId ? [{ label: "Unlink", action: "unlink", hint: "It is no ingredient after all. The prices its lines recorded go, except ones you edited." }] : []),
    { label: "Merge into…", action: "merge", hint: "The same product printed another way at this shop: its lines, names and values move to the one you pick." },
    r.ignored
      ? { label: "Stop ignoring", action: "unignore", hint: "Count it again among what needs you." }
      : { label: "Ignore", action: "ignore", hint: "Not worth identifying, such as a one-off. It stops counting as open, here and on its receipts." },
  ];
}

function factsTable(p: ProductPage): string {
  if (!p.facts.length) return `<p class="ui-note">Nothing yet.</p>`;
  return `<table class="ui-table"><thead><tr><th scope="col">Value</th><th scope="col">Given</th><th scope="col" class="ui-number ui-hide-narrow">When</th></tr></thead><tbody>${p.facts
    .map((f) => {
      const ref = f.reference
        ? f.source === "receipt"
          ? ` <a class="ui-link" href="${escapeHtml(formatAddress({ view: "receipts", item: f.reference }))}">receipt</a>`
          : f.reference.startsWith("ingredient ")
            ? ` <a class="ui-link" href="${escapeHtml(formatAddress({ view: "ingredients", item: f.reference.slice("ingredient ".length) }))}">ingredient</a>`
            : /^https?:/.test(f.reference)
            ? ` <a class="ui-link" href="${escapeHtml(f.reference)}" target="_blank" rel="noreferrer">page</a>`
            : ` <span class="ui-note">${escapeHtml(f.reference)}</span>`
        : "";
      return `<tr><td>${escapeHtml(fieldWords(f.field))}: ${escapeHtml(factValue(f))}</td><td><span class="ui-note">${escapeHtml(sourceWords(f.source))}</span>${ref}</td><td class="ui-number ui-hide-narrow"><span class="ui-note">${escapeHtml(shortDate(f.createdAt))}</span></td></tr>`;
    })
    .join("")}</tbody></table>`;
}

function sightingsTable(p: ProductPage): string {
  if (!p.sightings.length) return `<p class="ui-note">Not on any receipt now.</p>`;
  return `<table class="ui-table"><thead><tr><th scope="col">Day</th><th scope="col">Printed</th><th scope="col" class="ui-number">Price</th><th scope="col">Receipt</th></tr></thead><tbody>${p.sightings
    .map((s) => {
      const qty = s.quantity === null ? "" : ` <span class="ui-note">${s.quantity}${s.unit ? ` ${escapeHtml(s.unit)}` : ""}</span>`;
      return `<tr><td><a href="${escapeHtml(formatAddress({ view: "receipts", item: s.receiptId }))}">${escapeHtml(shortDate(s.seenAt))}</a></td>
        <td>${escapeHtml(s.printed)}${qty}</td>
        <td class="ui-number">${s.price.toFixed(2)} <span class="ui-note">${escapeHtml(s.currency)}</span></td>
        <td>${s.confirmed ? stateLabel("done", "Confirmed") : stateLabel("waiting", "To check")}${s.pricedAs ? "" : ` <span class="ui-note">not priced</span>`}</td></tr>`;
    })
    .join("")}</tbody></table>`;
}

function details(p: ProductPage): string {
  const r = p.product;
  const s = productState(r);
  const ingredient = r.ingredientId
    ? `<a class="ui-link" href="${escapeHtml(formatAddress({ view: "ingredients", item: r.ingredientId }))}">${escapeHtml(r.ingredientName ?? "Ingredient")}</a>`
    : null;
  return `<div class="food-page">
    <div class="ui-actions">${stateLabel(s.state, s.words)}<span class="rv-space"></span>${actions(p).map(button).join("")}</div>
    <div class="food-two">
      <section class="food-about" aria-label="The product">
        ${section(
          "Product",
          facts([
            ["Shop", r.storeName],
            ["Brand", r.brand],
            ["Barcode", r.barcode],
            ["Category", categoryWords(r.category)],
            ["Package", r.packageGrams === null ? null : `${r.packageGrams} g`],
          ]),
        )}
        ${ingredient ? `<p>Is the ingredient ${ingredient}${r.linkSource && r.linkSource !== "manual" ? ` <span class="ui-note">(${r.linkSource === "ai" ? "the AI's proposal" : "by a rule"})</span>` : ""}.</p>` : ""}
        ${section("Printed as", `<p class="ui-note">${p.keys.map((k) => escapeHtml(k.replace(/^code:/, "code "))).join(" · ") || "–"}</p>`)}
      </section>
      <div class="food-rest">
        ${section(`Seen on ${p.sightings.length} line${p.sightings.length === 1 ? "" : "s"}`, sightingsTable(p))}
        ${section("Where each value came from", factsTable(p))}
      </div>
    </div></div>`;
}

const fields = (p: ProductPage | null): Field[] => [
  { name: "name", label: "Name", value: p?.product.name ?? "", required: true, hint: "Clearer than the receipt's, if you like; the printed names stay under Printed as." },
  { name: "brand", label: "Brand", value: p?.product.brand ?? "" },
  { name: "barcode", label: "Barcode", value: p?.product.barcode ?? "", hint: "8 to 14 digits, from the package." },
  {
    name: "category",
    label: "Category",
    type: "select",
    value: p?.product.category ?? "",
    options: [["", "Not known"], ...(p?.categories ?? []).map((c): [string, string] => [c, categoryWords(c)])],
  },
  { name: "packageGrams", label: "Package", unit: "g", type: "number", min: 0, value: p?.product.packageGrams ?? null },
];

async function send(method: "PUT" | "POST" | "DELETE", url: string, body?: unknown): Promise<ProductPage> {
  return must<ProductPage>(await api.matchingRequest<ProductPage>(method, url, body), "product");
}

async function save(v: Values, p: ProductPage | null): Promise<string> {
  if (!p) throw new Error("Products are made from receipts");
  const changed = changedFields(p.product, v);
  if (Object.keys(changed).length) await send("PUT", path(p.product.id), changed);
  return p.product.id;
}

async function chooseIngredient(p: ProductPage): Promise<string | null> {
  const all = await loadIngredients();
  const picked = await pickOne(
    `What is “${p.product.name}”?`,
    "Every line it was seen on is priced as this ingredient.",
    (search) =>
      all
        .filter((i) => !i.is_archived && (!search || matches(`${i.name} ${i.brand ?? ""}`, search)))
        .slice(0, 60)
        .map((i) => ({ id: i.id, title: i.name, detail: i.brand ?? "", current: i.id === p.product.ingredientId })),
    "No ingredient has that name.",
  );
  return picked?.id ?? null;
}

async function newIngredient(p: ProductPage): Promise<string | null> {
  const d = drafts.get(p.product.id);
  let id: string | null = null;
  const value = (key: string, label: string, v: number | undefined) => ({ name: key, label, unit: key === "kcal" ? "kcal per 100 g" : "g per 100 g", type: "number" as const, min: 0, required: true, value: v ?? null });
  await askFields(
    "New ingredient",
    d ? "Filled in from Open Food Facts. The product is linked to it once it is created." : "The product is linked to it once it is created.",
    [
      { name: "name", label: "Name", value: d?.name ?? p.product.name, required: true },
      value("kcal", "Calories", d?.caloriesPer100g),
      value("protein", "Protein", d?.proteinPer100g),
      value("carbs", "Carbs", d?.carbsPer100g),
      value("fat", "Fat", d?.fatPer100g),
    ],
    "Create and link",
    async (v) => {
      const res = (await api.createIngredient({
        name: String(v.name),
        caloriesPer100g: Number(v.kcal),
        proteinPer100g: Number(v.protein),
        carbsPer100g: Number(v.carbs),
        fatPer100g: Number(v.fat),
        fiberPer100g: null,
        sugarPer100g: null,
        sodiumPer100g: null,
        brand: d?.brand ?? p.product.brand,
        barcode: d?.barcode ?? p.product.barcode,
      })) as { success?: boolean; data?: { id?: string }; error?: string };
      if (res?.success === false || !res?.data?.id) throw new Error(res?.error ?? "The ingredient was not created");
      id = res.data.id;
    },
  );
  if (id) await loadIngredients(true);
  return id;
}

async function link(p: ProductPage, ingredientId: string): Promise<void> {
  const page = await send("PUT", path(p.product.id, "/ingredient"), { ingredientId });
  const n = page.priced ?? 0;
  toast(n ? `Priced ${n} line${n === 1 ? "" : "s"}` : "Linked", "ok");
}

async function act(action: string, p: ProductPage): Promise<boolean> {
  const id = p.product.id;
  switch (action) {
    case "lookup": {
      let barcode = p.product.barcode;
      if (!barcode) {
        await askFields("Look up a barcode", "The digits under the bars on the package.", [{ name: "barcode", label: "Barcode", required: true }], "Look up", async (v) => {
          barcode = String(v.barcode).trim();
        });
        if (!barcode) return false;
      }
      const page = await send("POST", path(id, "/lookup"), { barcode });
      if (page.draft) drafts.set(id, page.draft);
      toast(`Open Food Facts: ${page.draft?.name ?? "found"}`, "ok");
      return true;
    }
    case "link": {
      const ingredient = await chooseIngredient(p);
      if (!ingredient) return false;
      await link(p, ingredient);
      return true;
    }
    case "new-ingredient": {
      const ingredient = await newIngredient(p);
      if (!ingredient) return false;
      await link(p, ingredient);
      return true;
    }
    case "unlink":
      if (!(await confirmDialog("Unlink the ingredient?", "The prices its lines recorded go, except ones you edited.", "Unlink", "btn-error"))) return false;
      await send("DELETE", path(id, "/ingredient"));
      return true;
    case "ignore":
    case "unignore":
      await send("POST", path(id, `/${action}`));
      return true;
    case "merge": {
      const { products } = await loadProducts();
      const others = products.filter((o) => o.storeId === p.product.storeId && o.id !== id);
      const picked = await pickOne(
        `Merge “${p.product.name}” into…`,
        `The same product at ${p.product.storeName}, printed another way. This one goes; its lines and values move.`,
        (search) => others.filter((o) => !search || matches(`${o.name} ${o.brand ?? ""}`, search)).slice(0, 60).map((o) => ({ id: o.id, title: o.name, detail: o.ingredientName ?? o.brand ?? "", side: `${o.seen}×` })),
        "No other product of this shop has that name.",
      );
      if (!picked) return false;
      const kept = await send("POST", path(id, "/merge"), { into: picked.id });
      toast(`Merged into ${kept.product.name}`, "ok");
      goTo("products", kept.product.id);
      return false;
    }
  }
  return false;
}

/** One product: what it is, where it was seen, and where each value came from. */
export function mountProduct(root: HTMLElement, id: string): () => void {
  return mountItemPage<ProductPage>(root, id, {
    view: "products",
    list: "Products",
    noun: "product",
    load: async (wanted) => {
      const res = await api.matchingRequest<ProductPage>("GET", path(wanted));
      return res.success && res.data ? res.data : null;
    },
    title: (p) => p.product.name,
    history: () => ({ table: "products", id }),
    details,
    onDetails: (element, p, reload) => {
      const onClick = (event: Event): void => {
        const target = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-action]");
        if (!target) return;
        target.disabled = true;
        act(target.dataset.action ?? "", p)
          .then((changed) => (changed ? reload() : undefined))
          .catch((e: unknown) => toast(e instanceof Error ? e.message : String(e), "err"))
          .finally(() => {
            target.disabled = false;
          });
      };
      element.addEventListener("click", onClick);
      return () => element.removeEventListener("click", onClick);
    },
    form: { fields, save },
  });
}
