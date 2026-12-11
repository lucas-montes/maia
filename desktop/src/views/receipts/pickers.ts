import { api, isEnvelopeFailure, unwrapList, type FinanceAccount, type FinanceTransaction, type MatchingLine, type MatchingPage, type StoreDetails } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { searchPayments, shopWords, type PaymentFilters } from "../../lib/receiptCandidates";
import type { Reading } from "../../lib/receiptReading";
import { ingredientsAtom } from "../../lib/stores";
import { transactionLabel } from "../../lib/transactionLabel";
import { matches } from "../../ui/listState";
import type { Field } from "../../ui/form";
import { button } from "../../ui/parts";
import { askFields, openDialog, pickOne, type PickMore } from "../../ui/picker";
import { money } from "./list";

/* Choosing the shop, the payment and the ingredients of a receipt. */

interface IngredientRow {
  id: string;
  name: string;
  brand?: string | null;
  is_archived?: boolean;
}

async function listOf<T>(request: Promise<unknown>): Promise<T[]> {
  const res = await request.catch(() => null);
  return res && !isEnvelopeFailure(res as never) ? (unwrapList(res as never) as T[]) : [];
}

export const loadStores = (): Promise<StoreDetails[]> => listOf<StoreDetails>(api.listStores());

/** The ingredients, read once and kept; `again` after one was added. */
export async function loadIngredients(again = false): Promise<IngredientRow[]> {
  const state = ingredientsAtom.get();
  if (state.items.length && !again) return state.items as IngredientRow[];
  const items = await listOf<IngredientRow>(api.listIngredients());
  ingredientsAtom.set({ ...ingredientsAtom.get(), items });
  return items;
}

export async function pickStore(page: MatchingPage): Promise<string | null> {
  const stores = await loadStores();
  const picked = await pickOne(
    "Which shop is this receipt from?",
    "The shop learns the name on this receipt.",
    (search) =>
      stores
        .filter((s) => !search || matches(`${s.name} ${s.brand ?? ""} ${s.city ?? ""} ${s.country ?? ""}`, search))
        .map((s) => ({ id: s.id, title: s.name, detail: [s.city, s.country, s.taxId].filter(Boolean).join(", "), current: s.id === page.store?.id })),
    "No shop fits. Cancel, and create one from the receipt.",
  );
  return picked?.id ?? null;
}

/** Finds the transaction that paid for the receipt: filters for the amount,
 *  the days around it, the account and words of its description, and for each
 *  row why it fits. Rows another receipt holds are shown but cannot be picked. */
export async function findPayment(page: MatchingPage, reading: Reading | null, receiptDay: number): Promise<string | null> {
  const [ledger, accounts] = await Promise.all([listOf<FinanceTransaction>(api.listTransactions()), listOf<FinanceAccount>(api.listAccounts())]);
  const clues = {
    id: page.receiptId,
    total: reading?.total ?? null,
    currency: reading?.currency ?? null,
    date: receiptDay,
    shop: shopWords(page.store?.name, page.store?.brand, reading?.merchant, reading?.brand),
    cardLast4: reading?.cardLast4 ?? null,
  };
  const label = (t: FinanceTransaction): string => `${transactionLabel(t)} ${t.note ?? ""} ${t.category ?? ""} ${t.accountName ?? ""}`;
  const filters: PaymentFilters = { text: "", amount: clues.total === null ? "any" : "near", days: 7, account: "" };
  const choice = (name: string, options: [string, string][], chosen: string, words: string): string =>
    `<span class="rv-switch" role="group" aria-label="${escapeHtml(words)}"><small>${escapeHtml(words)}</small>${options.map(([v, w]) => `<button type="button" data-filter="${name}" data-value="${v}" aria-pressed="${v === chosen}">${escapeHtml(w)}</button>`).join("")}</span>`;
  const said = [reading?.merchant, reading?.total === null || reading?.total === undefined ? "" : money(reading.total, reading.currency), new Date(receiptDay).toLocaleDateString(), reading?.cardLast4 ? `card ·${reading.cardLast4}` : ""].filter(Boolean).join(" · ");
  const { dialog, close, onCancel } = openDialog(
    `<header><div><h2>Which payment is this receipt?</h2><p>${escapeHtml(said)}. Loosen the filters until it shows up.</p></div>${button({ label: "Cancel", action: "cancel" })}</header>
    <div class="rv-pay-filters">
      <input class="ui-field" type="search" placeholder="Words of the description" aria-label="Words of the description" />
      <span data-slot="amount"></span><span data-slot="days"></span>
      <select class="ui-field" aria-label="Account"><option value="">All accounts</option>${accounts.map((a) => `<option value="${escapeHtml(a.id)}">${escapeHtml(a.name)}</option>`).join("")}</select>
    </div>
    <div class="rv-pay" role="list"></div>
    <small>Nothing fits? Its statement may not be imported yet: the rules link it when it is. Leaving it open is fine.</small>`,
    "Find the payment",
  );
  const search = dialog.querySelector("input[type='search']") as HTMLInputElement;
  const account = dialog.querySelector("select") as HTMLSelectElement;
  const list = dialog.querySelector(".rv-pay") as HTMLElement;
  const paint = (): void => {
    (dialog.querySelector("[data-slot='amount']") as HTMLElement).innerHTML = choice("amount", [["exact", "exact"], ["near", "±1"], ["any", "any"]], filters.amount, "Amount");
    (dialog.querySelector("[data-slot='days']") as HTMLElement).innerHTML = choice("days", [["7", "±7 days"], ["30", "±30"], ["", "any"]], filters.days === null ? "" : String(filters.days), "Days");
    const rows = searchPayments(ledger, clues, filters, label).slice(0, 80);
    list.innerHTML = rows.length
      ? rows
          .map(
            (r) => `<button type="button" role="listitem" data-pick="${escapeHtml(r.t.id)}"${r.taken ? " disabled" : ""}${r.t.id === page.transactionId ? ` aria-current="true"` : ""}>
              <span>${escapeHtml(new Date(r.t.date).toLocaleDateString(undefined, { day: "numeric", month: "short" }))}</span>
              <span class="rv-pay-what">${escapeHtml(transactionLabel(r.t))}</span>
              <span>${escapeHtml(r.t.accountName ?? "")}</span>
              <span class="ui-number">${escapeHtml(money(r.t.amount, r.t.currencyCode))}</span>
              <span class="rv-reasons">${r.taken ? "<small>the payment of another receipt</small>" : r.reasons.map((x) => `<span class="${x.good ? "is-good" : ""}">${escapeHtml(x.words)}</span>`).join("")}</span>
            </button>`,
          )
          .join("")
      : `<p>Nothing with these filters.</p>`;
  };
  return new Promise((resolve) => {
    const done = (id: string | null): void => {
      close();
      resolve(id);
    };
    onCancel(() => done(null));
    search.addEventListener("input", () => {
      filters.text = search.value;
      paint();
    });
    account.addEventListener("change", () => {
      filters.account = account.value;
      paint();
    });
    dialog.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      const filter = target.closest<HTMLElement>("[data-filter]");
      if (filter) {
        const v = filter.dataset.value ?? "";
        if (filter.dataset.filter === "amount") filters.amount = v as PaymentFilters["amount"];
        else filters.days = v ? Number(v) : null;
        paint();
        return;
      }
      const id = target.closest<HTMLButtonElement>("[data-pick]:enabled")?.dataset.pick;
      if (id) done(id);
    });
    paint();
    search.focus();
  });
}

const WEIGHED = ["kg", "g", "l", "ml"];

/** What the ingredient picker answers: an ingredient, or another way to settle the line. */
export type LineChoice = { id: string; packageGrams?: number } | { other: string };

/** Picks the ingredient a line is. `more` adds other answers, such as a new
 *  ingredient or not food; `step` says where a walk through the lines is. */
export async function pickIngredient(line: MatchingLine, more: PickMore[] = [], step = ""): Promise<LineChoice | null> {
  const all = await loadIngredients();
  const likely = new Set(line.candidates.map((c) => c.id));
  const weighed = WEIGHED.includes(line.unit ?? "");
  const picked = await pickOne<number | undefined>(
    `What is “${line.name}”?`,
    `${step ? `${step}. ` : ""}${money(line.price, line.currency)}. Its price is kept for the ingredient, and the shop learns the name.`,
    (search) =>
      all
        .filter((i) => !i.is_archived && (!search || matches(`${i.name} ${i.brand ?? ""}`, search)))
        .sort((a, b) => Number(likely.has(b.id)) - Number(likely.has(a.id)))
        .slice(0, 60)
        .map((i) => ({ id: i.id, title: i.name, detail: i.brand ?? "", side: likely.has(i.id) ? "Likely" : "", current: i.id === line.matched?.ingredientId })),
    "No ingredient has that name.",
    weighed
      ? undefined
      : {
          html: `<label class="ui-labelled">Package size, g, if you know it<input class="ui-field" inputmode="decimal" data-grams style="width: 8rem" /></label>`,
          read: (dialog) => {
            const grams = Number(dialog.querySelector<HTMLInputElement>("[data-grams]")?.value.trim().replace(",", "."));
            return grams > 0 ? grams : undefined;
          },
        },
    more,
  );
  if (!picked) return null;
  if (picked.id.startsWith("@")) return { other: picked.id.slice(1) };
  return { id: picked.id, ...(picked.extra ? { packageGrams: picked.extra } : {}) };
}

/** What a new shop is made with: its name, and every identifier it gets, as
 *  the `details` of `POST /receipt-pictures/:id/store`. */
export interface NewShop {
  name: string;
  details: Record<string, string | null>;
}

/** The new shop's name and identifiers, filled in from the receipt, to check
 *  and correct before it is made; null when closed. What is shown is what the
 *  shop gets: a field left empty stays empty. */
export async function askNewShop(proposed: string, r: Reading | null): Promise<NewShop | null> {
  let made: NewShop | null = null;
  const text = (name: string, label: string, value: string | null | undefined, hint?: string): Field => ({ name, label, value: value ?? "", ...(hint ? { hint } : {}) });
  const country = r?.country && r.country.trim().length === 2 ? r.country.trim().toUpperCase() : "";
  const fields: Field[] = [
    { name: "name", label: "Name", value: proposed, required: true, hint: "How it shows in Maia: the chain and its country, like Lidl Hrvatska." },
    text("legalName", "Legal name", r?.merchant, "As printed. The name on this receipt is learned either way, so the next one finds the shop."),
    text("brand", "Brand", r?.brand),
    { name: "country", label: "Country", value: country, hint: "Two letters, like HR or FR.", check: (t) => (!t || /^[A-Za-z]{2}$/.test(t.trim()) ? null : "Two letters") },
    text("taxId", "Tax number", r?.taxId),
    { name: "taxIdKind", label: "Kind of number", type: "select", value: r?.taxIdKind ?? "", options: [["", "Not printed"], ["oib", "OIB"], ["siret", "SIRET"], ["siren", "SIREN"], ["vat", "VAT"], ["other", "Other"]] },
    text("vatNumber", "VAT number", r?.vatNumber),
    text("address", "Address", r?.address),
    text("postcode", "Postcode", r?.postcode),
    text("city", "City", r?.city),
    text("website", "Website", r?.website),
  ];
  await askFields("New shop", "Everything below is what the shop is created with, filled in from the receipt. Correct or clear any of it.", fields, "Create the shop", async (v) => {
    const value = (k: string): string | null => {
      const t = String(v[k] ?? "").trim();
      return t || null;
    };
    made = {
      name: String(v.name).trim(),
      details: Object.fromEntries(["legalName", "brand", "country", "taxId", "taxIdKind", "vatNumber", "address", "postcode", "city", "website"].map((k) => [k, value(k)])),
    };
  });
  return made;
}

/** The categories a product that is not food can have. */
export const NOT_FOOD: [string, string][] = [
  ["household", "Household"],
  ["hygiene", "Hygiene"],
  ["other", "Other"],
];

/** Asks what kind of thing a product that is not food is; null when closed. */
export async function askNotFood(name: string): Promise<string | null> {
  let category: string | null = null;
  await askFields(
    "Not food",
    `“${name}” needs no ingredient. Every line of this product, on every receipt, counts as settled.`,
    [{ name: "category", label: "It is", type: "select", value: "household", options: NOT_FOOD, required: true }],
    "Save",
    async (v) => {
      category = String(v.category);
    },
  );
  return category;
}

/** Creates an ingredient from the few values it cannot do without, and returns its id. */
export async function newIngredient(name: string): Promise<string | null> {
  let id: string | null = null;
  const value = (key: string, label: string) => ({ name: key, label, unit: key === "kcal" ? "kcal per 100 g" : "g per 100 g", type: "number" as const, min: 0, required: true });
  await askFields(
    "New ingredient",
    "The line is matched to it once it is created.",
    [{ name: "name", label: "Name", value: name, required: true }, value("kcal", "Calories"), value("protein", "Protein"), value("carbs", "Carbs"), value("fat", "Fat")],
    "Create and match",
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
        brand: null,
        barcode: null,
      })) as { success?: boolean; data?: { id?: string }; error?: string };
      if (res?.success === false || !res?.data?.id) throw new Error(res?.error ?? "The ingredient was not created");
      id = res.data.id;
    },
  );
  if (id) await loadIngredients(true);
  return id;
}
