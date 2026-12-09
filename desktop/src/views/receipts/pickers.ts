import { api, isEnvelopeFailure, unwrapList, type FinanceTransaction, type MatchingLine, type MatchingPage, type StoreDetails } from "../../lib/api";
import { rankCandidates } from "../../lib/receiptCandidates";
import { ingredientsAtom } from "../../lib/stores";
import { transactionLabel } from "../../lib/transactionLabel";
import { matches } from "../../ui/listState";
import { askFields, pickOne } from "../../ui/picker";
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

export async function pickTransaction(page: MatchingPage): Promise<string | null> {
  const ledger = await listOf<FinanceTransaction>(api.listTransactions());
  const label = (t: FinanceTransaction): string => `${transactionLabel(t)} ${t.note ?? ""} ${t.category ?? ""} ${t.accountName ?? ""} ${money(t.amount)}`;
  // The server's candidates first; a search reaches every transaction.
  const offered = page.transactionCandidates.filter((c) => !c.rejected).flatMap((c) => ledger.find((t) => t.id === c.transactionId) ?? []);
  const picked = await pickOne(
    "Which transaction paid for this receipt?",
    "The likely ones are shown first. Search to see all of them.",
    (search) =>
      (search ? rankCandidates(ledger, { id: page.receiptId, total: null, currency: null, date: Date.now() }, search, label).slice(0, 50) : offered).map((t) => ({
        id: t.id,
        title: transactionLabel(t),
        detail: [t.accountName, new Date(t.date).toLocaleDateString()].filter(Boolean).join(", "),
        side: money(t.amount, t.currencyCode),
        current: t.id === page.transactionId,
      })),
    "None is likely. Search for it.",
  );
  return picked?.id ?? null;
}

const WEIGHED = ["kg", "g", "l", "ml"];

export async function pickIngredient(line: MatchingLine): Promise<{ id: string; packageGrams?: number } | null> {
  const all = await loadIngredients();
  const likely = new Set(line.candidates.map((c) => c.id));
  const weighed = WEIGHED.includes(line.unit ?? "");
  const picked = await pickOne<number | undefined>(
    `What is “${line.name}”?`,
    `${money(line.price, line.currency)}. Its price is kept for the ingredient, and the shop learns the name.`,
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
  );
  return picked && { id: picked.id, ...(picked.extra ? { packageGrams: picked.extra } : {}) };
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
