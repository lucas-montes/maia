import { api, type Receipt } from "../lib/api";
import { escapeHtml, setHtml } from "../lib/dom";
import { correctionOf, draftOf, emptyLine, KINDS, sums, UNITS, type Draft } from "../lib/receiptEdit";

/** Opens the form that corrects a receipt's reading, beside its picture.
 *  `onSaved` runs once the server took the correction. */
export function openReceiptEditor(receipt: Receipt, onSaved: () => void): void {
  const host = document.getElementById("modal-root");
  if (!host || !receipt.parsedJson) return;
  const stored = receipt.parsedJson;
  let draft: Draft;
  try {
    draft = draftOf(stored);
  } catch {
    return;
  }
  const untouched = JSON.stringify(draft);
  let saving = false;

  const input = (path: string, value: string, label: string, cls = "w-full", type = "text"): string =>
    `<input class="input input-bordered input-xs ${cls}" type="${type}" data-path="${path}" value="${escapeHtml(value)}" aria-label="${label}" />`;
  const select = (path: string, value: string, options: [string, string][], label: string, cls = "w-full"): string =>
    `<select class="select select-bordered select-xs ${cls}" data-path="${path}" aria-label="${label}">${options
      .map(([v, t]) => `<option value="${v}" ${v === value ? "selected" : ""}>${t}</option>`)
      .join("")}</select>`;
  const field = (label: string, control: string): string =>
    `<label class="block text-xs text-ink-500">${label}<div class="mt-0.5">${control}</div></label>`;
  const action = (name: string, label: string, hint: string, i = ""): string =>
    `<button class="btn btn-ghost btn-xs" type="button" data-edit="${name}" data-i="${i}" title="${hint}">${label}</button>`;
  const same = (values: string[]): [string, string][] => values.map((v) => [v, v]);

  const formHtml = (): string => `
    <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
      <div class="col-span-2">${field("Shop's legal name", input("merchant", draft.merchant, "Shop's legal name"))}</div>
      ${field("Brand", input("brand", draft.brand, "Brand"))}
      ${field("Country", input("country", draft.country, "Country"))}
      ${field("Date", input("day", draft.day, "Date", "w-full", "date"))}
      ${field("Total", input("total", draft.total, "Total"))}
      ${field("Currency", input("currency", draft.currency, "Currency"))}
      ${field("Paid by", select("paymentMethod", draft.paymentMethod, [["", "not printed"], ["card", "card"], ["cash", "cash"], ["other", "other"]], "Paid by"))}
      ${field("Card's last 4 digits", input("cardLast4", draft.cardLast4, "Card's last 4 digits"))}
      <div class="col-span-2">${field("Tax number", input("taxId", draft.taxId, "Tax number"))}</div>
      ${field("Kind of number", select("taxIdKind", draft.taxIdKind, [["", "not printed"], ["oib", "OIB"], ["siret", "SIRET"], ["siren", "SIREN"], ["vat", "VAT"], ["other", "other"]], "Kind of number"))}
    </div>
    <h4 class="mt-4 mb-1 text-sm text-ink-200">Lines</h4>
    <div class="overflow-x-auto"><table class="w-full min-w-[36rem] text-left text-xs text-ink-500">
      <thead><tr><th class="font-normal">Name</th><th class="font-normal">Qty</th><th class="font-normal">Unit</th><th class="font-normal">Unit price</th><th class="font-normal">Discount</th><th class="font-normal">Line total</th><th class="font-normal">Kind</th><th></th></tr></thead>
      <tbody>${draft.lines
        .map(
          (l, i) => `<tr>
            <td class="w-full min-w-40 py-0.5 pr-1">${input(`lines.${i}.name`, l.name, "Name")}</td>
            <td class="pr-1">${input(`lines.${i}.quantity`, l.quantity, "Quantity", "w-14")}</td>
            <td class="pr-1">${select(`lines.${i}.unit`, l.unit, [["", "–"], ...same(UNITS)], "Unit", "w-16")}</td>
            <td class="pr-1">${input(`lines.${i}.unitPrice`, l.unitPrice, "Unit price", "w-16")}</td>
            <td class="pr-1">${input(`lines.${i}.discount`, l.discount, "Discount", "w-16")}</td>
            <td class="pr-1">${input(`lines.${i}.price`, l.price, "Line total", "w-16")}</td>
            <td class="pr-1">${select(`lines.${i}.kind`, l.kind, same(KINDS), "Kind", "w-24")}</td>
            <td>${action("remove-line", "✕", "This line is not on the receipt. A price it recorded goes with it.", String(i))}</td>
          </tr>`,
        )
        .join("")}</tbody>
    </table></div>
    ${action("add-line", "+ Add a line", "Add a line the reading missed")}
    <h4 class="mt-3 mb-1 text-sm text-ink-200">Discounts on the whole receipt</h4>
    ${draft.discounts
      .map(
        (x, i) => `<div class="mb-1 flex gap-1">${input(`discounts.${i}.description`, x.description, "Discount")}${input(`discounts.${i}.amount`, x.amount, "Amount taken off", "w-20")}${action("remove-discount", "✕", "Remove this discount", String(i))}</div>`,
      )
      .join("")}
    ${action("add-discount", "+ Add a discount", "Add an amount taken off the whole receipt")}`;

  host.innerHTML = `
    <dialog class="modal modal-open" aria-label="Correct the reading">
      <div class="modal-box flex max-h-[92vh] w-11/12 max-w-6xl flex-col overflow-hidden">
        <div class="border-b border-surface-800 pb-3">
          <h3 class="font-semibold text-ink-100">Correct the reading</h3>
          <p class="mt-1 text-xs text-ink-500">Prices, the store and an automatic link follow what you change. Your matches stay.</p>
        </div>
        <div class="flex min-h-0 flex-1 gap-4 py-3">
          <div class="hidden w-1/3 shrink-0 overflow-auto md:block" data-slot="picture"><div class="text-xs text-ink-500">Loading the picture…</div></div>
          <div class="min-w-0 flex-1 overflow-auto" data-slot="form"></div>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2 border-t border-surface-800 pt-3">
          <div class="min-w-0 flex-1 text-xs" data-slot="status" aria-live="polite"></div>
          <button class="btn btn-ghost btn-sm" type="button" data-edit="cancel">Cancel</button>
          <button class="btn btn-primary btn-sm" type="button" data-edit="save">Save</button>
        </div>
      </div>
    </dialog>`;
  const dialog = host.firstElementChild as HTMLElement;
  const form = dialog.querySelector<HTMLElement>("[data-slot='form']")!;
  const status = dialog.querySelector<HTMLElement>("[data-slot='status']")!;
  const save = dialog.querySelector<HTMLButtonElement>("[data-edit='save']")!;

  const showSums = (): void => {
    const s = sums(draft);
    status.className = `min-w-0 flex-1 text-xs ${s.agree ? "text-ok-400" : "text-warn-400"}`;
    status.textContent = s.agree
      ? `The lines add up to the total, ${s.total.toFixed(2)}`
      : `The lines make ${s.lines.toFixed(2)}, the total is ${s.total.toFixed(2)}`;
  };
  const fail = (message: string): void => {
    status.className = "min-w-0 flex-1 text-xs text-err-400";
    status.textContent = message;
  };
  const paint = (): void => {
    setHtml(form, formHtml());
    showSums();
  };
  const close = (): void => {
    document.removeEventListener("keydown", onKey, true);
    dialog.remove();
  };
  const cancel = (): void => {
    if (saving) return;
    if (JSON.stringify(draft) === untouched || window.confirm("Discard your corrections?")) close();
  };
  const onKey = (e: KeyboardEvent): void => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    cancel();
  };

  const submit = async (): Promise<void> => {
    if (saving) return;
    const out = correctionOf(stored, draft);
    if ("error" in out) return fail(out.error);
    saving = true;
    save.disabled = true;
    const res = await api
      .matchingRequest("PUT", `/receipt-pictures/${encodeURIComponent(receipt.id)}/reading`, out.correction)
      .catch((e) => ({ success: false, error: String(e) }) as never);
    saving = false;
    save.disabled = false;
    if (!res.success) return fail(res.error ?? "Could not save the correction");
    close();
    onSaved();
  };

  // Typing changes the draft in place, so the field keeps its focus.
  const typed = (event: Event): void => {
    const el = event.target as HTMLInputElement | HTMLSelectElement;
    const path = el.dataset.path?.split(".");
    if (!path) return;
    const [key, i, part] = path;
    if (part === undefined) (draft as unknown as Record<string, string>)[key] = el.value;
    else (draft[key as "lines" | "discounts"][Number(i)] as unknown as Record<string, string>)[part] = el.value;
    showSums();
  };
  form.addEventListener("input", typed);
  form.addEventListener("change", typed);
  dialog.addEventListener("click", (event) => {
    const el = (event.target as HTMLElement).closest<HTMLElement>("[data-edit]");
    if (!el) return;
    const i = Number(el.dataset.i);
    switch (el.dataset.edit) {
      case "cancel":
        return cancel();
      case "save":
        return void submit();
      case "add-line":
        draft.lines.push(emptyLine());
        paint();
        form.querySelector<HTMLElement>(`[data-path='lines.${draft.lines.length - 1}.name']`)?.focus();
        return;
      case "remove-line":
        draft.lines.splice(i, 1);
        return paint();
      case "add-discount":
        draft.discounts.push({ description: "", amount: "" });
        return paint();
      case "remove-discount":
        draft.discounts.splice(i, 1);
        return paint();
    }
  });
  document.addEventListener("keydown", onKey, true);
  paint();

  const picture = dialog.querySelector<HTMLElement>("[data-slot='picture']")!;
  void api
    .readReceiptPicture(receipt.id)
    .then((res) => {
      if (!res.success || !res.data) throw new Error(res.error ?? "Image unavailable");
      const img = Object.assign(document.createElement("img"), {
        className: "w-full rounded",
        alt: "The receipt",
        src: `data:${res.data.contentType};base64,${res.data.base64}`,
      });
      picture.replaceChildren(img);
    })
    .catch((e: unknown) => {
      picture.textContent = e instanceof Error ? e.message : String(e);
    });
}
