import { formatAddress, goTo } from "../../lib/address";
import { api, type MatchingLine, type MatchingPage, type ProductRow, type Receipt, type ReceiptEffect, type StoreRecommendation } from "../../lib/api";
import { el, escapeHtml, formatEpoch } from "../../lib/dom";
import { guardForm, mayLeave } from "../../lib/leave";
import { confirmDialog, toast } from "../../lib/overlay";
import { categoryWords } from "../../lib/products";
import { merged, mergeSources, withTyped, fromJsonText, type Column, type Group } from "../../lib/receiptCompare";
import { dateDoubt, paidWith, storeEnrichment, totals } from "../../lib/receiptFacts";
import type { Draft } from "../../lib/receiptEdit";
import { issueSentence } from "../../lib/receiptIssues";
import { attemptSummary, effectSentence, openTarget, readingNote, recommendationSentence, splitEffects } from "../../lib/receiptPage";
import { addressLine, readReading, type Reading } from "../../lib/receiptReading";
import { changesMade, decidedBy } from "../../lib/receiptSteps";
import { listState } from "../../ui/listState";
import { mountHistorySection } from "../../ui/history";
import { button, emptyList, errorText, notice, path, problem, type ButtonSpec } from "../../ui/parts";
import { askFields } from "../../ui/picker";
import { afterThis, jsonHtml, placeIn } from "../../ui/review";
import { mountZoom } from "../../ui/zoomPan";
import { chooseReading, compareChanged, compareHtml, startCompare, type CompareState } from "./compareView";
import { KIND_WORDS, lineFields, startCorrection, sumHtml, type Corrector } from "./correct";
import { confirmReceipt, deleteReceipt, loadReceipts, pickStrategy, readWithStrategy, reopenReceipt, waitingIds } from "./data";
import { money, receiptDay, receiptName } from "./list";
import { askNewProduct, askNewShop, findPayment, pickLineProduct, pickStore } from "./pickers";
import { CREATE, lineProductItems } from "../../lib/lineProducts";
import { attachCombobox, comboboxHtml } from "../../ui/combobox";
import { loadProducts } from "../products";

const READING_MS = 3000;
/** How much of the printed name an ingredient must share to be offered for a line. */
const LIKELY_INGREDIENT = 0.5;

/** What the page shows right of the picture and the JSON. */
type Pane = { kind: "receipt" } | { kind: "line"; line: number; form: Corrector } | { kind: "history" } | { kind: "compare"; s: CompareState };

/** The issues a block of the page already speaks for. */
const IN_BLOCKS = new Set(["date", "total", "lines_total", "store", "transaction", "lines"]);

/** One receipt: the picture and the final JSON on the left; the shop, date, lines,
 *  total, payment and details on the right. The server decides everything
 *  (`maia::matching`); this shows it and sends the user's choices back. */
export function mountReceiptDetail(root: HTMLElement, id: string): () => void {
  let receipt: Receipt | null = null;
  /** What was matched; null while the server does not say. */
  let page: MatchingPage | null = null;
  let offline = "";
  let pane: Pane = { kind: "receipt" };
  let showUndone = false;
  let busy = "";
  /** Lines whose product is being changed: their field shows instead of the product. */
  const choosing = new Set<number>();
  /** The shop's products, and the undo of each line's field. */
  let shopProducts: ProductRow[] = [];
  const fields: (() => void)[] = [];
  let failure = "";
  let closed = false;
  let release: (() => void) | null = null;
  let unzoom: (() => void) | null = null;

  const view = el(`
    <div class="rv-page">
      <header data-slot="head"></header>
      <div class="rv-notes" data-slot="notes" aria-live="polite"></div>
      <div class="rv-body">
        <aside class="rv-source" data-look="both" aria-label="The receipt as it came">
          <div class="rv-picture" data-slot="picture"><small>Loading the picture</small></div>
          <div class="rv-final"><div class="rv-final-head" data-slot="json-head"></div><pre class="rv-json" data-slot="json"></pre></div>
        </aside>
        <div class="rv-doc" data-slot="doc"></div>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;

  // ---- Drawing ----

  let disposeChanges: (() => void) | undefined;
  const render = (): void => {
    if (!receipt) return;
    slot("head").innerHTML = head(receipt);
    renderNotes();
    renderJson();
    const doc = slot("doc");
    const top = doc.scrollTop;
    disposeChanges?.();
    disposeChanges = undefined;
    doc.innerHTML = pane.kind === "history" ? historyHtml() : pane.kind === "compare" ? compareHtml(pane.s) : receiptHtml(receipt);
    const changes = doc.querySelector<HTMLElement>("[data-slot='every-change']");
    if (changes)
      disposeChanges = mountHistorySection(changes, { table: "receipts", id }, { href: formatAddress({ view: "receipts", item: id }), label: "the receipt" }, () => void load(), "Every change, with who and when");
    doc.scrollTop = top;
    attachFields();
  };

  const renderNotes = (): void => {
    const busyReading = receipt?.uploadStatus === 4;
    const strategies = page?.readWith?.strategies ?? [];
    const strategy = strategies.find((s) => s.id === page?.readState?.strategyId)?.name ?? null;
    const reading = readingNote(page?.readState?.state, strategy);
    // Without a reading, the page itself says why there is none.
    const failed = !receipt?.confirmedAt && !busyReading && receipt?.parsed ? page?.readState?.lastFailure?.summary : "";
    const issues = busyReading ? [] : (page?.issues ?? []).filter((i) => !IN_BLOCKS.has(i.code));
    const fault = issues.find((i) => i.severity === "fault");
    const more = page?.readState?.state === "needs_review" && strategies.length > 1 ? ". Another strategy may read more: Read ▾" : "";
    const said = issues.filter((i) => i !== fault).map((i) => issueSentence(i) + (i.severity === "info" ? more : ""));
    slot("notes").innerHTML = [
      failure ? problem(failure) : "",
      offline ? problem(`Only what was read is shown, and nothing can be changed: ${offline}`) : "",
      reading ? notice(`<span>${escapeHtml(reading)}</span>`) : "",
      failed ? notice(`<span>Last read failed: ${escapeHtml(failed)}. The earlier reading is shown; History has each try.</span>`) : "",
      fault ? notice(`<span>${escapeHtml(issueSentence(fault))}</span>${offline ? "" : button({ label: "Match again", action: "rematch" })}`) : "",
      said.length ? notice(`<span>${said.map(escapeHtml).join("<br>")}</span>`) : "",
      busy ? `<small>${escapeHtml(busy)}</small>` : "",
    ].join("");
  };

  /** The final JSON: the reading matching uses, the user's fixes included. */
  const renderJson = (): void => {
    let raw: unknown = null;
    try {
      raw = JSON.parse(receipt?.parsedJson ?? "null");
    } catch {
      raw = receipt?.parsedJson;
    }
    const can = !!receipt?.parsedJson && !locked() && !offline;
    slot("json-head").innerHTML = `<small>Final JSON${receipt?.corrected ? " · with your fixes" : page?.readBy ? ` · ${escapeHtml(page.readBy)}` : ""}</small>${
      can ? `<span class="rv-space"></span>${button({ label: "Edit", action: "edit-json", hint: "Fix the final JSON by hand, beside what a model read." })}${button({ label: "Compare with models", action: "compare", hint: "The final beside each model's reading: take a value across, or type it." })}` : ""
    }`;
    slot("json").innerHTML = raw === null ? "<span>Nothing was read yet</span>" : jsonHtml(raw, "items", pane.kind === "line" ? pane.line : null);
    if (pane.kind === "line") slot("json").querySelector("mark")?.scrollIntoView({ block: "center" });
  };

  const head = (r: Receipt): string => {
    const { place, previous, next } = placeIn(id, waitingIds(), listState("receipts").order);
    const locked = !!r.confirmedAt;
    const reading = r.uploadStatus === 4;
    const stored = !!(r.remotePath || r.archivedPath);
    const can = !locked && !reading && !offline;
    const step = (label: string, to: string | null): string => button({ label, action: "step", disabled: to === null, data: { to: to ?? "" } });
    const main: ButtonSpec[] =
      pane.kind === "compare"
        ? [{ label: "Cancel", action: "cancel", hint: "Leave without saving." }, { label: "Save final", kind: "main", action: "save-final", hint: "Make this the final reading. Prices, dates and the shop follow; your other choices stay." }]
        : locked
          ? [{ label: "Reopen", action: "reopen", hint: "Unlock the receipt to change it again. Its picture moves back out of the archive." }]
          : r.parsed
            ? [{ label: place ? "Confirm and next" : "Confirm", kind: "main", action: "confirm", disabled: reading, hint: `Use once the shop, lines and payment look right. Locks the receipt and files its picture${place ? ", then opens the next receipt that needs you" : ""}. Reopen undoes it.` }]
            : stored
              ? [{ label: "Read ▾", kind: "main", action: "read", disabled: !can, hint: "Choose a strategy (AI › Strategies) to read the shop, date, lines and total." }]
              : [];
    const ok = (page?.readings ?? []).filter((x) => x.outcome === "ok").length;
    // Once read, Read ▾ sits with the tools; before, it is the main button.
    const reads: ButtonSpec[] =
      stored && r.parsed && pane.kind !== "compare"
        ? [
            { label: "Read ▾", action: "read", disabled: !can, hint: "Read it again with a strategy you choose. Every answer is kept to compare; a new reading becomes the final only if it misses less and you have not fixed anything." },
            { label: `Compare readings${ok ? ` · ${ok}` : ""}`, action: "compare", disabled: !can, hint: "The final beside each model's reading: take a value across, type it, or edit it as JSON." },
          ]
        : [];
    const rematch = page?.read && can && pane.kind !== "compare" ? button({ label: "Match again", action: "rematch", hint: "Run the rules again for the shop, the payment and the lines. Use after importing a statement or adding ingredients or shops. Nothing you chose is changed." }) : "";
    return `<div class="rv-bar">${path("Receipts", formatAddress({ view: "receipts", item: null }), [receiptName(r), receiptDay(r)].filter(Boolean).join(", "))}<span class="rv-space"></span><small>${escapeHtml(place)}</small>${step("Previous", previous)}${step("Next", next)}</div>
      <div class="rv-bar rv-tools"><span class="rv-space"></span>${reads.map(button).join("")}${rematch}${main.map(button).join("")}</div>`;
  };

  // ---- The receipt ----

  const locked = (): boolean => !!receipt?.confirmedAt || receipt?.uploadStatus === 4 || !page;

  /** One block of the page: a label, what is decided, its buttons, and what more
   *  it has to say under it. `tone`: open needs the user, bad is probably wrong. */
  const block = (label: string, body: string, actions: ButtonSpec[] = [], more = "", tone: "" | "open" | "bad" = ""): string =>
    `<section class="rv-block${tone ? ` is-${tone}` : ""}"><h2>${escapeHtml(label)}</h2><div class="rv-block-body">${body}</div><div class="ui-actions">${actions.map(button).join("")}</div>${more ? `<div class="rv-more">${more}</div>` : ""}</section>`;

  const value = (main: string, note = "", cls = ""): string => `<p class="${cls}">${escapeHtml(main)}</p>${note ? `<small>${escapeHtml(note)}</small>` : ""}`;

  const receiptHtml = (r: Receipt): string => {
    const reading = readReading(r.parsedJson);
    if (!reading) return `${emptyList(r.uploadStatus === 4 ? "Being read" : "Not read yet", r.uploadStatus === 4 ? "It shows up here as soon as the model is done." : (r.parseError ?? "Read it, and what it says shows up here."))}${detailsHtml(r, null)}`;
    return `${shopHtml(reading)}${dateHtml(r, reading)}${linesHtml(reading)}${totalHtml(reading)}${paymentHtml(reading)}${detailsHtml(r, reading)}`;
  };

  // -- Shop --

  const shopHtml = (reading: Reading): string => {
    const s = page?.store;
    if (!page) return block("Shop", value(reading.merchant ?? "Not read", addressLine(reading)));
    if (s) {
      const open: ButtonSpec = { label: "Open", action: "open", data: { view: "stores", id: s.id }, hint: "The shop's page: its identifiers and every receipt from it." };
      const actions: ButtonSpec[] = locked()
        ? [open]
        : [
            { label: "Change", action: "pick-store", hint: "Put the receipt on another shop. The rules won't choose this one again for it." },
            { label: "Rename", action: "rename", hint: "Rename the shop everywhere, not only on this receipt." },
            open,
          ];
      const about = [s.legalName, s.city, s.country, s.taxId ? `${(s.taxIdKind ?? "tax").toUpperCase()} ${s.taxId}` : ""].filter(Boolean).join(", ");
      const more: string[] = [];
      if (!locked()) {
        const add = storeEnrichment(s, reading);
        if (add.length)
          more.push(
            `<div class="rv-strip is-info"><span>This receipt knows more: ${add.map((a) => `${escapeHtml(a.label)} <b>${escapeHtml(a.value)}</b>`).join(", ")}</span>${button({ label: "Add to the shop", action: "enrich", hint: "Fill in what the shop has empty. A value it has is never changed: a different one means a different shop." })}</div>`,
          );
        for (const rec of page.recommendations.filter((x): x is Extract<StoreRecommendation, { kind: "rename" }> => x.kind === "rename"))
          more.push(`<div class="rv-strip"><span>${escapeHtml(recommendationSentence(rec))}</span>${button({ label: `Rename to “${rec.proposed}”`, action: "rename-to", data: { store: rec.storeId, name: rec.proposed } })}</div>`);
      }
      return block("Shop", value(s.name, [decidedBy(page.storeSource), about].filter(Boolean).join(" · ")), actions, more.join(""));
    }
    if (locked()) return block("Shop", value("Not known", `The receipt says ${reading.merchant ?? "nothing"}`), [], "", "open");
    const same = page.recommendations.find((x): x is Extract<StoreRecommendation, { kind: "sameStore" }> => x.kind === "sameStore");
    if (same)
      return block(
        "Shop",
        value(`Is it ${same.store.name}?`, `The rules are not sure: ${recommendationSentence(same)}`, "is-open"),
        [{ label: `Yes, ${same.store.name}`, kind: "main", action: "store", data: { store: same.store.id }, hint: "Put the receipt on this shop. Its name is learned, so the next receipt finds it by itself." }, { label: "Another…", action: "pick-store" }],
        "",
        "open",
      );
    const created = page.recommendations.find((x): x is Extract<StoreRecommendation, { kind: "newStore" }> => x.kind === "newStore");
    if (created)
      return block(
        "Shop",
        value(`New shop: ${created.proposed}`, `From the receipt: ${[reading.taxId ? `${(reading.taxIdKind ?? "tax").toUpperCase()} ${reading.taxId}` : "", addressLine(reading)].filter(Boolean).join(" · ") || "nothing more"}`, "is-open"),
        [{ label: "Create it", kind: "main", action: "create-store", data: { name: created.proposed }, hint: "A new shop, filled in with what the receipt says about it." }, { label: "It's one I have…", action: "pick-store" }],
        created.conflictsWith ? `<small>${escapeHtml(recommendationSentence(created))}</small>` : "",
        "open",
      );
    return block(
      "Shop",
      value("Not known yet", `The receipt says ${reading.merchant ?? "nothing"}`, "is-open"),
      [
        { label: "Choose…", kind: "main", action: "pick-store", hint: "Pick the shop from your list." },
        { label: "New shop…", action: "create-store", data: { name: reading.brand ?? reading.merchant ?? "" }, hint: "Create it from what the receipt says: you see and correct every field first." },
      ],
      "",
      "open",
    );
  };

  // -- Date --

  const longDay = (reading: Reading): string => {
    const date = new Date(`${reading.date?.slice(0, 10)}T12:00:00`);
    if (Number.isNaN(date.getTime())) return reading.date ?? "";
    const time = /T(\d{2}:\d{2})/.exec(reading.date ?? "")?.[1];
    return `${date.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: "numeric" })}${time ? `, ${time}` : ""}`;
  };

  const dateHtml = (r: Receipt, reading: Reading): string => {
    const doubt = r.confirmedAt ? null : dateDoubt(reading, r.createdAt, page?.issues);
    const actions: ButtonSpec[] = locked() ? [] : [{ label: "Change", action: "fix-date", hint: "Correct the day the model read. Prices move to it." }];
    const fix = doubt?.fix && !locked() ? button({ label: `Use ${new Date(`${doubt.fix}T12:00:00`).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })}`, kind: "main", action: "fix-date", data: { day: doubt.fix } }) : "";
    return block("Date", value(longDay(reading) || "Not read", doubt?.why ?? (r.corrected ? "with your fixes" : ""), doubt ? "is-bad" : ""), actions, fix, doubt ? "bad" : "");
  };

  // -- Lines --

  /** Lines the user still has to settle: sold, and without a product. */
  const openLines = (): MatchingLine[] => (page?.lines ?? []).filter((l) => l.kind === "product" && !l.product);

  const quantity = (l: Pick<MatchingLine, "quantity" | "unit">): string => (l.quantity === null || l.quantity === 1 ? "" : `${l.quantity}${l.unit ? ` ${l.unit}` : ""}`);

  /** The line's product, linked to its page, and its category. */
  const productHtml = (l: MatchingLine): string => {
    const p = l.product!;
    const href = escapeHtml(formatAddress({ view: "products", item: p.id }));
    const note = p.ignored ? "ignored" : p.category ? categoryWords(p.category).toLowerCase() : "";
    return `<a class="ui-link" href="${href}" title="The product: every receipt it is on, its category and ingredient"><b>${escapeHtml(p.name)}</b></a>${note ? ` <small>${escapeHtml(note)}</small>` : ""}${ingredientHtml(l)}`;
  };

  /** The product's ingredient, or the likely one to use; food and drink only. */
  const ingredientHtml = (l: MatchingLine): string => {
    const p = l.product!;
    if (p.ingredientId) {
      const href = escapeHtml(formatAddress({ view: "ingredients", item: p.ingredientId }));
      return ` <small>· <a class="ui-link" href="${href}" title="The ingredient this product is: its lines are priced as it">${escapeHtml(p.ingredientName ?? "ingredient")}</a></small>`;
    }
    // Below half the printed words, the likely one is mostly a shared word ("filet", "xxl"): not offered.
    const best = l.candidates.find((c) => c.learned || c.score >= LIKELY_INGREDIENT);
    if (p.ignored || !best || (p.category !== null && p.category !== "food" && p.category !== "drink")) return "";
    return `<span class="rv-ingredient"><small>Ingredient <span class="ui-state-waiting">${escapeHtml(best.name)}${best.brand ? ` (${escapeHtml(best.brand)})` : ""}?</span></small>${button({
      label: "Use",
      action: "use-ingredient",
      data: { product: p.id, ingredient: best.id },
      hint: "The product is this ingredient: every line it was seen on is priced as it, confirmed receipts too. Another one is chosen on the product's page.",
    })}</span>`;
  };

  /** What the line is: its product, a likely one to accept, or the field that finds or creates one. */
  const whatItIs = (l: MatchingLine): string => {
    if (l.kind !== "product") return `<span class="rv-quiet">${escapeHtml(KIND_WORDS[l.kind] ?? l.kind)}</span>`;
    const line = String(l.line);
    if (!page?.store) return button({ label: "Choose the shop first", action: "pick-store", hint: "A line's product is one of the shop's: say which shop this is." });
    if (l.product && !choosing.has(l.line))
      return `<span class="rv-offer">${productHtml(l)}<span class="rv-space"></span>${button({ label: "Change", action: "change-product", data: { line }, hint: "It is another product, or a new one." })}</span>`;
    const best = l.productCandidates?.[0];
    if (best && !choosing.has(l.line))
      return `<span class="rv-offer"><span class="ui-state-waiting">${escapeHtml(best.name)}?</span>${button({ label: "Use", kind: "main", action: "use-product", data: { line, product: best.id }, hint: "A product of this shop with a name like this one. The shop learns how it is printed." })}<span class="rv-space"></span>${button({ label: "Something else…", action: "change-product", data: { line } })}</span>`;
    return comboboxHtml(`line-${line}`, `What is ${l.name}?`, "Find a product, or type a name to create one");
  };

  /** The line's price; with its own discount, the price before it and what was taken off. */
  const priceHtml = (l: MatchingLine): string => {
    const reading = readReading(receipt?.parsedJson ?? null);
    const currency = l.currency === reading?.currency ? "" : l.currency;
    const discount = reading?.items[l.line]?.discount ?? 0;
    const paid = escapeHtml(money(l.price, currency));
    if (!(discount > 0)) return paid;
    return `<span class="rv-discounted" title="${escapeHtml(`${money(l.price + discount)} before a discount of ${money(discount)}`)}"><s>${escapeHtml(money(l.price + discount))}</s> <span class="rv-discount">−${escapeHtml(money(discount))}</span></span> ${paid}`;
  };

  const lineHtml = (l: MatchingLine): string => {
    if (pane.kind === "line" && pane.line === l.line) return lineEditor(l, pane.form);
    const product = l.kind === "product";
    const open = openLines().includes(l);
    return `<tr class="${open ? "rv-left" : ""}${product ? "" : " rv-quiet"}">
        <td><span class="rv-printed">${escapeHtml(l.name)}</span> <span class="rv-quiet">${escapeHtml(quantity(l))}</span></td>
        <td class="rv-what">${whatItIs(l)}</td>
        <td class="ui-number">${priceHtml(l)}</td>
        <td class="ui-number">${locked() ? "" : button({ label: "Edit", action: "edit-line", data: { line: String(l.line) }, hint: "Fix how this line was read, or remove it." })}</td>
      </tr>`;
  };

  /** The line opened where it stands: what was read, and what it is. */
  const lineEditor = (l: MatchingLine, form: Corrector): string => {
    const i = form.draft.lines.findIndex((x) => x.from === l.line);
    if (i < 0) return "";
    const what =
      l.kind === "product"
        ? `${whatItIs(l)}${l.product ? `<div class="ui-actions">${button({ label: "Not this product", action: "unlink-product", data: { line: String(l.line) }, hint: "The shop forgets this printing; every line printed so is without a product again." })}</div>` : ""}`
        : `<p class="rv-quiet">Not something sold: it has no product.</p>`;
    return `<tr class="rv-line-open"><td colspan="4">
        <div class="rv-line-halves">
          <div><small>As read</small><div class="rv-edit">${lineFields(form.draft, i)}</div></div>
          <div><small>What it is</small>${what}</div>
        </div>
        <div class="rv-line-foot">${button({ label: "Remove line", kind: "danger", action: "drop-line", hint: "Take the line out of the reading, for something the model made up or read twice." })}<span class="rv-sum" data-slot="sum" aria-live="polite">${sumHtml(form.draft)}</span><span class="rv-space"></span>${button({ label: "Cancel", action: "cancel" })}${button({ label: "Done", kind: "main", action: "save", hint: "Save how it was read." })}</div>
      </td></tr>`;
  };

  const linesHtml = (reading: Reading): string => {
    const lines: MatchingLine[] = page?.read
      ? page.lines
      : reading.items.map((it, line) => ({ line, name: it.name, kind: it.kind, quantity: it.quantity, unit: it.unit, price: it.price, currency: it.currency, matched: null, candidates: [] }));
    if (!lines.length) return block("Lines", value("No lines were read"), [], "", "open");
    const sold = lines.filter((l) => l.kind === "product");
    const open = page ? openLines() : [];
    const settle = open.length ? button({ label: `Settle ${open.length} open line${open.length === 1 ? "" : "s"}`, action: "settle", hint: "Go through only the lines without a product, one at a time." }) : "";
    return `<section class="rv-block rv-block-lines"><div class="rv-block-top"><h2>Lines</h2><small>${sold.length - open.length} of ${sold.length} settled</small><span class="rv-space"></span>${settle}</div>
      <table class="rv-lines"><thead><tr><th>Printed</th><th>What it is</th><th class="ui-number">Price</th><th><span class="sr-only">Edit</span></th></tr></thead><tbody>${lines.map(lineHtml).join("")}</tbody></table></section>`;
  };

  // -- Total --

  const totalHtml = (reading: Reading): string => {
    const t = totals(reading);
    const said = (code: string): boolean => !!page?.issues.some((i) => i.code === code);
    // The server says whether it is wrong: lines in another currency, say, are not compared.
    const wrong = page ? said("lines_total") : !t.agree;
    const n = reading.items.length;
    if (t.printed === null || said("total"))
      return block(
        "Total",
        value("No total was read", `The ${n} lines make ${money(t.lines, reading.currency)}. Without a total no payment can be found.`, "is-bad"),
        locked() ? [] : [{ label: `Use ${money(t.lines)}`, kind: "main", action: "fix-total", data: { total: String(t.lines) } }, { label: "Change", action: "fix-total" }],
        "",
        "bad",
      );
    const cell = (label: string, amount: string, cls = "", note = ""): string =>
      `<div><small>${escapeHtml(label)}</small><p class="${cls}">${escapeHtml(amount)}</p>${note ? `<small>${escapeHtml(note)}</small>` : ""}</div>`;
    const diff = t.difference ?? 0;
    const match = cell(t.agree ? "They match" : "Difference", t.agree ? "✓" : `${diff > 0 ? "+" : "−"}${money(Math.abs(diff))}`, t.agree ? "ui-state-done" : wrong ? "is-bad" : "");
    let body: string;
    if (t.savings > 0) {
      const onLines = reading.items.filter((l) => (l.discount ?? 0) > 0).length;
      const parts = [
        t.lineDiscounts > 0 ? `${money(t.lineDiscounts)} on ${onLines} line${onLines === 1 ? "" : "s"}` : "",
        t.discounts > 0 ? `${money(t.discounts)} on the receipt${t.included ? ", already in the lines" : ""}` : "",
      ].filter(Boolean);
      const repeated = t.repeated > 0 ? `<small class="rv-quiet">The reading also lists ${money(t.repeated)} of discounts that are the lines' own again; they are counted once.</small>` : "";
      body = `<div class="rv-totals">${cell(`Before discounts, ${n} lines`, money(t.beforeDiscounts, reading.currency))}${cell("Discounts", `−${money(t.savings, reading.currency)}`, "rv-discount", parts.join(" · "))}${cell("With the discounts", money(t.lines, reading.currency), "", `printed ${money(t.printed, reading.currency)}`)}${match}</div>${repeated}`;
    } else {
      const linesLabel = `Sum of the ${n} lines`;
      body = `<div class="rv-totals">${cell("Printed", money(t.printed, reading.currency))}${cell(linesLabel, money(t.lines, reading.currency))}${match}</div>`;
    }
    const why = !wrong ? "" : diff > 0 ? "The lines make less than the total: a line is probably missing or misread." : "The lines make more than the total: a line may be read twice, or a discount is missing.";
    return block("Total", body, locked() || !wrong ? [] : [{ label: "Change", action: "fix-total", hint: "Correct the total the model read." }], why ? `<small>${escapeHtml(why)}</small>` : "", wrong ? "bad" : "");
  };

  // -- Payment --

  const paymentHtml = (reading: Reading): string => {
    const method = paidWith(reading);
    const methodRow = `<div class="rv-pay-row"><small>Method</small><div>${value(method || "Not on the receipt", method ? "as the receipt says" : "the rules look for a card or bank payment", method ? "" : "is-open")}</div><div class="ui-actions">${locked() ? "" : button({ label: method ? "Change" : "Set…", action: "fix-method", hint: "Correct how it was paid: card, cash or other, and the card's last digits." })}</div></div>`;
    if (!page) return block("Payment", methodRow);
    const linked = page.transactionId;
    // A confirmed receipt without a transaction can still be given one.
    const may = receipt?.uploadStatus !== 4 && !offline && (!receipt?.confirmedAt || !linked);
    const cash = reading.paymentMethod === "cash";
    let tx: string;
    let actions: ButtonSpec[] = [];
    let more = "";
    if (linked) {
      const label = page.effects.find((e) => e.kind === "transaction_linked" && e.undoneAt === null && e.targetId === linked)?.targetLabel;
      tx = value(label ?? "Linked", decidedBy(page.linkSource), "is-done");
      actions = [
        ...(may ? [{ label: "Change", action: "pick-transaction", hint: "Link another transaction. The rules won't pick this one again." }, { label: "Unlink", action: "unlink", hint: "Take the link off; the transaction stays." }] : []),
        { label: "Open", action: "open", data: { view: "transactions", id: linked } },
      ];
    } else if (cash) {
      tx = value("None expected for cash", "");
      actions = may ? [{ label: "Link one anyway…", action: "pick-transaction" }] : [];
    } else {
      tx = value("Open, not linked yet", "It is linked by itself when a statement brings it. Leaving it open is fine.", "is-info");
      actions = may ? [{ label: "Search…", action: "pick-transaction", hint: "Find the transaction among every expense: by amount, days, account and words." }] : [];
      if (may)
        more = page.transactionCandidates
          .filter((c) => !c.rejected)
          .slice(0, 3)
          .map((c) => {
            const why = [c.exactAmount ? "same amount" : "", c.cardMatch ? "same card" : "", c.merchantMatch ? "same shop" : ""].filter(Boolean).join(", ");
            return `${button({ label: `${c.label}, ${new Date(c.date).toLocaleDateString()}, ${money(c.amount, c.currencyCode)}`, action: "link", data: { transaction: c.transactionId }, hint: "Link the receipt to this transaction." })}<small>${escapeHtml([c.accountName, why].filter(Boolean).join(": "))}</small>`;
          })
          .join("");
    }
    const txRow = `<div class="rv-pay-row"><small>Transaction</small><div>${tx}</div><div class="ui-actions">${actions.map(button).join("")}</div>${more ? `<div class="rv-more">${more}</div>` : ""}</div>`;
    return `<section class="rv-block rv-block-pay"><h2>Payment</h2><div class="rv-block-body">${methodRow}${txRow}</div></section>`;
  };

  // -- Details --

  const detailsHtml = (r: Receipt, reading: Reading | null): string => {
    const dl = (rows: [string, string | null | undefined, string?][]): string =>
      `<dl>${rows
        .filter(([, v]) => v)
        .map(([k, v, cls]) => `<dt>${escapeHtml(k)}</dt><dd class="${cls ?? ""}">${escapeHtml(v!)}</dd>`)
        .join("")}</dl>`;
    const said = reading
      ? dl([
          ["Receipt number", reading.receiptNumber],
          ["Issued by", reading.merchant],
          ["Brand", reading.brand],
          ["Tax number", reading.taxId ? `${reading.taxIdKind ? `${reading.taxIdKind.toUpperCase()} ` : ""}${reading.taxId}` : null],
          ["VAT number", reading.vatNumber],
          ["Address", addressLine(reading)],
          ["Branch", reading.branch],
          ["Website", reading.website],
          ["Subtotal", reading.subtotal === null ? null : money(reading.subtotal, reading.currency)],
          ["VAT", reading.vat.map((v) => `${v.rate}% ${money(v.amount)}`).join(", ")],
          ["Discounts", reading.discounts.map((d) => `${d.description} −${money(d.amount)}`).join(", ")],
          ["Loyalty", reading.loyalty],
        ])
      : "";
    const attempts = page?.readings ?? [];
    const ok = attempts.filter((a) => a.outcome === "ok").length;
    const file = dl([
      ["Picture", r.archivedPath ?? r.remotePath, "rv-path"],
      ["On the phone", r.localPath, "rv-path"],
      ["Sent", formatEpoch(r.createdAt)],
      ["Read by", page?.readBy],
      ["Readings", attempts.length ? `${attempts.length} attempt${attempts.length === 1 ? "" : "s"}, ${ok} usable` : null],
      ["Confirmed", r.confirmedAt ? formatEpoch(r.confirmedAt) : null],
      ["Id", r.id, "rv-path"],
    ]);
    const actions: ButtonSpec[] = [
      ...(page ? [{ label: `History · ${changesMade(page.effects)}`, action: "history", hint: "What this receipt changed (prices, learned names, shops, the payment link), each to open, edit or undo, and every time it was read." }] : []),
      { label: "Delete receipt", kind: "danger", action: "delete", hint: "For a duplicate or a picture that isn't a receipt. The transaction stays; you choose which prices and names to undo." },
    ];
    return `<section class="rv-block rv-block-details"><h2>Details</h2><div class="rv-details">${said}${file}</div><div class="ui-actions">${actions.map(button).join("")}</div></section>`;
  };

  // ---- History ----

  const effectHtml = (e: ReceiptEffect): string => {
    const target = openTarget(e);
    const can = e.undoneAt === null && !locked();
    const gone = !e.targetLive && !e.targetTable.endsWith("aliases");
    const actions: ButtonSpec[] = [
      ...(target ? [{ label: "Open", action: "open", data: { view: target.view, id: target.id }, hint: "Go to what this changed." }] : []),
      ...(can
        ? [
            { label: "Edit", action: "edit-effect", data: { effect: e.id }, hint: "Decide again, such as another ingredient or transaction." },
            { label: "Undo", action: "undo", data: { effect: e.id }, hint: "Take this change back. It is remembered, so the rules won't redo it." },
          ]
        : []),
    ];
    return `<tr class="${e.undoneAt ? "rv-quiet" : ""}"><td>${e.undoneAt ? `<s>${escapeHtml(effectSentence(e))}</s>` : escapeHtml(effectSentence(e))}${gone ? ` <span class="rv-quiet">(gone)</span>` : ""}</td><td class="rv-who">${escapeHtml([decidedBy(e.source), e.model].filter(Boolean).join(", "))}</td><td><div class="ui-actions" style="justify-content: flex-end">${actions.map(button).join("")}</div></td></tr>`;
  };

  const historyHtml = (): string => {
    if (!page) return "";
    const { live, undone } = splitEffects(page.effects);
    const made = live.length ? `<table class="rv-lines"><tbody>${live.map(effectHtml).join("")}</tbody></table>` : emptyList("Nothing changed yet", "Prices, names and links this receipt makes are listed here, and can be undone.");
    const back = undone.length ? `${button({ label: showUndone ? "Hide undone" : `Show undone, ${undone.length}`, action: "toggle-undone" })}${showUndone ? `<table class="rv-lines"><tbody>${undone.map(effectHtml).join("")}</tbody></table>` : ""}` : "";
    const attempts = (page.readings ?? []).map(
      (a) => `<tr><td>${escapeHtml(`${a.modelId} (${a.model})`)}<br><small class="${a.outcome === "ok" ? "" : "ui-state-waiting"}">${escapeHtml([attemptSummary(a), a.error].filter(Boolean).join(": "))}</small></td><td class="rv-who">${escapeHtml(formatEpoch(a.createdAt))}</td></tr>`,
    );
    return `<div class="rv-block-top"><h2>History</h2><span class="rv-space"></span>${button({ label: "Back to the receipt", action: "history" })}</div>
      <section class="rv-block"><h2>What this receipt changed</h2><div class="rv-block-body rv-wide">${made}${back}</div></section>
      ${attempts.length ? `<section class="rv-block"><h2>Each time it was read</h2><div class="rv-block-body rv-wide"><table class="rv-lines"><tbody>${attempts.join("")}</tbody></table></div></section>` : ""}
      <div class="rv-block" data-slot="every-change"></div>`;
  };

  // ---- Comparing the final with the readings ----

  const openCompare = async (tab: "fields" | "json"): Promise<void> => {
    if (!receipt?.parsedJson || !(await mayLeave())) return;
    const base = receipt.parsedJson;
    await during("Loading the readings", async () => {
      const res = await api.receiptReadings(id);
      if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
      const final: Column = { key: "final", label: "Final", note: receipt?.corrected ? "with your fixes" : "", raw: JSON.parse(base) };
      const readings: Column[] = res.data.readings
        .filter((a) => a.outcome === "ok" && a.parsed)
        .sort((a, b) => b.createdAt - a.createdAt)
        .map((a) => {
          // A merge by field trust says where each group came from.
          const sources = a.modelId === "merged" ? mergeSources(a.rawText) : null;
          return { key: a.id, label: sources ? `Merged: ${sources}` : a.modelId, note: formatEpoch(a.createdAt), raw: a.parsed as Record<string, unknown> };
        });
      closeForm();
      const s = startCompare(base, final, readings, tab);
      pane = { kind: "compare", s };
      release = guardForm(() => compareChanged(s));
      return false;
    });
  };

  const saveFinal = async (): Promise<boolean> => {
    if (pane.kind !== "compare") return true;
    const s = pane.s;
    if (!compareChanged(s)) {
      closeForm();
      render();
      return true;
    }
    let correction: { base: string; reading: Record<string, unknown>; from: (number | null)[] };
    if (s.tab === "json") {
      const out = fromJsonText(s.base, s.text);
      if ("error" in out) {
        failure = `Not saved: ${out.error}`;
        renderNotes();
        return false;
      }
      correction = { base: s.base, ...out };
    } else {
      const { reading, from } = merged(s.cmp);
      const out = withTyped(reading, s.typed);
      if ("error" in out) {
        failure = `Not saved: ${out.error}`;
        renderNotes();
        return false;
      }
      correction = { base: s.base, reading: out.reading, from };
    }
    return during("Saving the final", async () => {
      const res = await api.matchingRequest("PUT", at("/reading"), correction);
      if (!res.success) throw new Error(res.error ?? "the server refused");
      closeForm();
      await load();
      return true;
    });
  };

  // ---- Loading ----

  const load = async (): Promise<void> => {
    try {
      const [row, matching] = await Promise.all([api.readReceipt(id), api.getReceiptMatching(id).catch((e) => ({ success: false, error: String(e), data: undefined }))]);
      if (closed) return;
      if (!row.success || !row.data) {
        receipt = null;
        slot("head").innerHTML = `<div class="rv-bar rv-tools">${path("Receipts", formatAddress({ view: "receipts", item: null }), "Not found")}</div>`;
        slot("doc").innerHTML = emptyList("This receipt no longer exists", row.error ?? "It may have been deleted.");
        (view.querySelector(".rv-source") as HTMLElement).hidden = true;
        return;
      }
      receipt = row.data;
      page = matching.success && matching.data ? whole(matching.data) : null;
      if (page?.store && !shopProducts.some((p) => p.storeId === page?.store?.id)) await loadShop();
      offline = page ? "" : (matching.error ?? "the server does not answer");
    } catch (e) {
      failure = `Could not load the receipt: ${errorText(e)}`;
    }
    if (!closed) render();
  };

  const loadPicture = async (): Promise<void> => {
    const box = slot("picture");
    try {
      const res = await api.readReceiptPicture(id);
      if (!res.success || !res.data) throw new Error(res.error ?? "no picture");
      if (closed) return;
      const src = `data:${res.data.contentType};base64,${res.data.base64}`;
      box.innerHTML = `<img src="${src}" alt="The receipt" />`;
      // Zoomed where it stands: the wheel at the pointer, a drag to move, Fit to go back.
      unzoom = mountZoom(box, box.querySelector("img") as HTMLImageElement);
    } catch (e) {
      if (!closed) box.innerHTML = `<small>The picture cannot be shown: ${escapeHtml(errorText(e))}</small>`;
    }
  };

  // ---- Changing ----

  /** An answer missing a list is read as an empty one, so the page still draws. */
  const whole = (p: MatchingPage): MatchingPage => ({ ...p, lines: p.lines ?? [], effects: p.effects ?? [], recommendations: p.recommendations ?? [], transactionCandidates: p.transactionCandidates ?? [], issues: p.issues ?? [] });

  const at = (suffix = ""): string => `/receipt-pictures/${encodeURIComponent(id)}${suffix}`;

  /** Runs one change at a time, saying what it does, and shows what came of it. */
  const during = async (words: string, work: () => Promise<boolean>): Promise<boolean> => {
    if (busy) return false;
    busy = words;
    failure = "";
    renderNotes();
    let done = false;
    try {
      done = await work();
    } catch (e) {
      failure = `${words}: ${errorText(e)}`;
    }
    busy = "";
    if (closed) return done;
    // The list's order and the counts follow what changed here.
    if (done) await loadReceipts().catch(() => {});
    if (!closed) render();
    return done;
  };

  /** Sends one choice. An answer that is the page replaces it. */
  const send = (words: string, method: "POST" | "PUT" | "DELETE", to: string, body?: unknown): Promise<boolean> =>
    during(words, async () => {
      const res = await api.matchingRequest<MatchingPage | Record<string, unknown>>(method, to, body);
      if (!res.success) throw new Error(res.error ?? "the server refused");
      const data = res.data as MatchingPage | undefined;
      if (data && "effects" in data && "lines" in data) page = whole(data);
      else await load();
      return true;
    });

  /** The product is the ingredient: every line it was seen on is priced as it. */
  const linkIngredient = (productId: string, ingredientId: string): Promise<boolean> =>
    during("Linking the ingredient", async () => {
      const res = await api.matchingRequest<{ priced?: number }>("PUT", `/products/${encodeURIComponent(productId)}/ingredient`, { ingredientId });
      if (!res.success) throw new Error(res.error ?? "the server refused");
      await load();
      const n = res.data?.priced ?? 0;
      toast(n ? `Priced ${n} line${n === 1 ? "" : "s"}` : "Linked", "ok");
      return true;
    });

  const linkTo = (transactionId: string) => send("Linking the payment", "PUT", at("/transaction"), { transactionId, source: "manual" });
  const chooseStore = (storeId: string) => send("Setting the shop", "PUT", at("/store"), { storeId, source: "manual" });

  const closeForm = (): void => {
    release?.();
    release = null;
    if (pane.kind === "line" || pane.kind === "compare") pane = { kind: "receipt" };
  };

  const openLine = async (line: number): Promise<void> => {
    if (!receipt?.parsedJson || !(await mayLeave())) return;
    closeForm();
    const form = startCorrection(id, receipt.parsedJson);
    if (!form) return toast("This reading cannot be edited: it is not readable. Read the receipt again.", "err");
    pane = { kind: "line", line, form };
    release = guardForm(form.changed);
    failure = "";
    render();
    slot("doc").querySelector<HTMLElement>(".rv-line-open .ui-field")?.focus();
  };

  /** Saves the open line, if it changed anything; false keeps it open. */
  const saveForm = async (): Promise<boolean> => {
    if (pane.kind !== "line") return true;
    const { form } = pane;
    if (!form.changed()) {
      closeForm();
      render();
      return true;
    }
    return during("Saving the line", async () => {
      const wrong = await form.save();
      if (wrong) {
        failure = `Not saved: ${wrong}`;
        return false;
      }
      closeForm();
      await load();
      return true;
    });
  };

  /** One fix of the final reading (the date, the total, how it was paid), sent as a correction. */
  const fixReading = async (words: string, change: (d: Draft) => void): Promise<boolean> => {
    if (!receipt?.parsedJson || !(await mayLeave())) return false;
    closeForm();
    const form = startCorrection(id, receipt.parsedJson);
    if (!form) {
      toast("This reading cannot be edited: it is not readable. Read the receipt again.", "err");
      return false;
    }
    change(form.draft);
    if (!form.changed()) return false;
    return during(words, async () => {
      const wrong = await form.save();
      if (wrong) throw new Error(wrong);
      await load();
      return true;
    });
  };

  const rename = async (storeId: string, current: string): Promise<void> => {
    await askFields("Rename the shop", "Everywhere, not only on this receipt.", [{ name: "name", label: "Name", value: current, required: true }], "Rename", async (v) => {
      if (v.name === current) return;
      const res = await api.matchingRequest("PUT", `/stores/${encodeURIComponent(storeId)}/name`, { name: v.name, receiptId: id });
      if (!res.success) throw new Error(res.error ?? "The shop was not renamed");
      await load();
    });
  };

  // -- A line's product --

  const shopName = (): string => page?.store?.name ?? "the shop";

  /** The line is that product of the shop; the shop learns the printing. */
  const linkProduct = async (line: number, productId: string): Promise<boolean> => {
    if (!(await saveForm())) return false;
    choosing.delete(line);
    return send("Setting the product", "PUT", at(`/lines/${line}/product`), { productId });
  };

  /** A new product of the shop for the line, named as typed or printed. */
  const createProduct = async (line: number, name: string): Promise<boolean> => {
    const made = await askNewProduct(name, shopName());
    if (!made || !(await saveForm())) return false;
    choosing.delete(line);
    const done = await send("Creating the product", "POST", at(`/lines/${line}/product`), made);
    if (done) void loadShop();
    return done;
  };

  /** The shop's products, for the lines' fields. */
  const loadShop = async (): Promise<void> => {
    const storeId = page?.store?.id;
    if (!storeId) return;
    try {
      shopProducts = (await loadProducts()).products.filter((p) => p.storeId === storeId);
    } catch {
      shopProducts = [];
    }
  };

  /** Makes each line's field find the shop's products; after every drawing. */
  const attachFields = (): void => {
    for (const undo of fields.splice(0)) undo();
    const doc = slot("doc");
    for (const l of page?.lines ?? []) {
      if (!doc.querySelector(`input[data-combo="line-${l.line}"]`)) continue;
      fields.push(
        attachCombobox(doc, `line-${l.line}`, {
          label: `Products of ${shopName()}`,
          items: (query) => lineProductItems(l, shopProducts, query, shopName()),
          pick: (item, query) => void (item.id === CREATE ? createProduct(l.line, query || l.name) : linkProduct(l.line, item.id)),
        }),
      );
    }
  };

  /** Goes through the open lines one at a time, until none is left or the user stops. */
  const settle = async (): Promise<void> => {
    if (!(await mayLeave())) return;
    closeForm();
    render();
    if (!page?.store) return void act["pick-store"]({});
    const skipped = new Set<number>();
    const count = openLines().length;
    const more = [
      { key: "n", label: "Create product", hint: "A product this shop did not have yet." },
      { key: "s", label: "Skip", hint: "Leave this one for later." },
    ];
    for (;;) {
      const open = openLines().filter((l) => !skipped.has(l.line));
      if (!open.length || closed) break;
      const l = open[0];
      // Settled ones left the open list; skipped ones are still in it.
      const choice = await pickLineProduct(l, shopProducts, shopName(), more, `Open line ${count - open.length + 1} of ${count}`);
      if (!choice) break;
      const done = "id" in choice ? await linkProduct(l.line, choice.id) : choice.other === "n" ? await createProduct(l.line, l.name) : false;
      if (!done) skipped.add(l.line);
    }
    if (!openLines().length) toast("Every line has its product", "ok");
  };

  const editEffect = async (e: ReceiptEffect): Promise<unknown> => {
    if (e.kind === "transaction_linked") return act["pick-transaction"]({});
    if ((e.kind === "price_recorded" || e.kind === "product_alias_learned") && e.line !== null) return openLine(e.line);
    if (e.kind === "store_renamed") return rename(e.targetId, String(e.after.name ?? ""));
    return act["pick-store"]({});
  };

  const leaveTo = (next: string | null): void => {
    if (next) goTo("receipts", next);
    else goTo("receipts");
  };

  const act: Record<string, (d: DOMStringMap, pressed?: HTMLElement) => unknown> = {
    step: (d) => d.to && goTo("receipts", d.to),
    confirm: async () => {
      const waiting = waitingIds();
      const next = waiting.includes(id) ? afterThis(id, waiting) : null;
      const inQueue = waiting.includes(id);
      if (await during("Confirming", () => confirmReceipt(id))) {
        if (inQueue) leaveTo(next);
        else await load();
      }
    },
    reopen: async () => (await during("Reopening", () => reopenReceipt(id))) && load(),
    read: async (_, pressed) => {
      if (!receipt) return;
      const strategy = await pickStrategy(pressed ?? view);
      if (strategy && (await during(`Sending it to ${strategy.name}`, () => readWithStrategy([receipt!], strategy)))) await load();
    },
    compare: () => openCompare("fields"),
    "edit-json": () => openCompare("json"),
    "compare-tab": async (d) => {
      if (pane.kind !== "compare") return;
      const s = pane.s;
      const to = d.value as "fields" | "json";
      if (to === s.tab) return;
      if (to === "json") {
        // What was taken or typed in Fields is the JSON's starting point.
        const out = withTyped(merged(s.cmp).reading, s.typed);
        if ("error" in out) {
          failure = out.error;
          renderNotes();
          return;
        }
        s.text = JSON.stringify(out.reading, null, 2);
      } else if (s.text !== s.jsonAt) {
        // Fields cannot show hand-typed JSON: going back drops it, after asking.
        if (!(await confirmDialog("Leave the JSON edits?", "Fields starts again from the final as saved. Save first to keep what you typed.", "Leave them"))) return;
      }
      s.tab = to;
      s.jsonAt = s.text;
      if (to === "fields") s.text = JSON.stringify(s.final.raw, null, 2);
      render();
    },
    take: (d) => {
      if (pane.kind !== "compare") return;
      const { cmp, typed } = pane.s;
      if (d.field) {
        const f = cmp.fields.find((x) => x.key === d.field);
        if (f) f.pick = 1;
        delete typed[d.field];
      } else {
        const row = cmp[d.group as Group][Number(d.row)];
        if (row) row.pick = row.cells[1] !== null ? 1 : null;
      }
      render();
    },
    untake: (d) => {
      if (pane.kind !== "compare") return;
      const row = pane.s.cmp[d.group as Group][Number(d.row)];
      if (row) row.pick = row.cells[0] !== null ? 0 : null;
      render();
    },
    "show-same": () => {
      if (pane.kind !== "compare") return;
      pane.s.showSame = !pane.s.showSame;
      render();
    },
    "save-final": saveFinal,
    delete: async () => {
      const next = afterThis(id, waitingIds());
      const inQueue = waitingIds().includes(id);
      if (await during("Deleting", () => deleteReceipt(id))) leaveTo(inQueue ? next : null);
    },
    rematch: () => send("Matching again", "POST", at("/match")),
    "edit-line": (d) => openLine(Number(d.line)),
    cancel: async () => {
      if (pane.kind === "compare" && !(await mayLeave())) return;
      closeForm();
      failure = "";
      render();
    },
    save: saveForm,
    "drop-line": async () => {
      if (pane.kind !== "line") return;
      const { line, form } = pane;
      form.draft.lines.splice(form.draft.lines.findIndex((x) => x.from === line), 1);
      // Still on the receipt when the server refuses, so start that line afresh.
      if (!(await saveForm())) {
        const why = failure;
        closeForm();
        failure = why;
        render();
      }
    },
    history: async () => {
      if (!(await mayLeave())) return;
      closeForm();
      pane = pane.kind === "history" ? { kind: "receipt" } : { kind: "history" };
      render();
    },
    "toggle-undone": () => {
      showUndone = !showUndone;
      render();
    },
    open: (d) => goTo(d.view as "stores" | "transactions" | "ingredients", d.id!),
    "pick-store": async () => {
      const store = page && (await pickStore(page));
      if (store) await chooseStore(store);
    },
    store: (d) => chooseStore(d.store!),
    "create-store": async (d) => {
      const reading = readReading(receipt?.parsedJson ?? null);
      const shop = await askNewShop(d.name || reading?.brand || reading?.merchant || "", reading);
      if (shop) await send("Creating the shop", "POST", at("/store"), { name: shop.name, details: shop.details, source: "manual" });
    },
    enrich: () => {
      const s = page?.store;
      const reading = readReading(receipt?.parsedJson ?? null);
      if (!s || !reading) return;
      const add = storeEnrichment(s, reading);
      return send("Adding to the shop", "PUT", `/stores/${encodeURIComponent(s.id)}/details`, Object.fromEntries(add.map((a) => [a.key, a.value])));
    },
    rename: () => page?.store && rename(page.store.id, page.store.name),
    "rename-to": (d) => send("Renaming the shop", "PUT", `/stores/${encodeURIComponent(d.store!)}/name`, { name: d.name, receiptId: id }),
    "fix-date": async (d) => {
      if (d.day) return fixReading("Changing the date", (draft) => (draft.day = d.day!));
      const reading = readReading(receipt?.parsedJson ?? null);
      let day = "";
      await askFields("The date", "The day printed on the receipt. Its prices move to it.", [{ name: "day", label: "Date", type: "date", value: reading?.date?.slice(0, 10) ?? "", required: true }], "Save", async (v) => {
        day = String(v.day);
      });
      if (day) await fixReading("Changing the date", (draft) => (draft.day = day));
    },
    "fix-total": async (d) => {
      if (d.total) return fixReading("Setting the total", (draft) => (draft.total = d.total!));
      const reading = readReading(receipt?.parsedJson ?? null);
      let total = "";
      await askFields("The total", "As printed on the receipt.", [{ name: "total", label: "Total", type: "number", value: reading?.total ?? null, required: true, min: 0 }], "Save", async (v) => {
        total = String(v.total);
      });
      if (total) await fixReading("Setting the total", (draft) => (draft.total = total));
    },
    "fix-method": async () => {
      const reading = readReading(receipt?.parsedJson ?? null);
      let chosen: { method: string; card: string } | null = null;
      await askFields(
        "How it was paid",
        "As printed on the receipt. Whether a transaction is linked is apart from this.",
        [
          { name: "method", label: "Paid by", type: "select", value: reading?.paymentMethod ?? "", options: [["", "Not printed"], ["card", "Card"], ["cash", "Cash"], ["other", "Other"]] },
          { name: "card", label: "Card's last 4 digits", value: reading?.cardLast4 ?? "", check: (t) => (!t || /^\d{4}$/.test(t) ? null : "Four digits") },
        ],
        "Save",
        async (v) => {
          chosen = { method: String(v.method ?? ""), card: String(v.card ?? "") };
        },
      );
      const c = chosen as { method: string; card: string } | null;
      if (c)
        await fixReading("Changing how it was paid", (draft) => {
          draft.paymentMethod = c.method;
          draft.cardLast4 = c.card;
        });
    },
    "pick-transaction": async () => {
      if (!page) return;
      const reading = readReading(receipt?.parsedJson ?? null);
      if (!reading || !receipt) return;
      // A date that looks wrong is searched around its likely fix, or when the picture came in.
      const doubt = dateDoubt(reading, receipt.createdAt, page.issues);
      const printed = new Date(`${(doubt ? doubt.fix : reading.date)?.slice(0, 10)}T12:00:00`).getTime();
      const transaction = await findPayment(page, reading, Number.isNaN(printed) ? receipt.createdAt : printed);
      if (transaction) await linkTo(transaction);
    },
    link: (d) => linkTo(d.transaction!),
    unlink: () => send("Unlinking the payment", "DELETE", at("/transaction")),
    "use-product": (d) => linkProduct(Number(d.line), d.product!),
    "use-ingredient": (d) => linkIngredient(d.product!, d.ingredient!),
    "change-product": (d) => {
      choosing.add(Number(d.line));
      render();
      slot("doc").querySelector<HTMLInputElement>(`input[data-combo="line-${d.line}"]`)?.focus();
    },
    "unlink-product": async (d) => (await saveForm()) && send("Taking the product off", "DELETE", at(`/lines/${d.line}/product`)),
    settle,
    "edit-effect": (d) => {
      const e = page?.effects.find((x) => x.id === d.effect);
      return e && editEffect(e);
    },
    undo: (d) => send("Undoing", "POST", at(`/effects/${encodeURIComponent(d.effect!)}/undo`)),
  };

  view.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-action]");
    const action = target?.dataset.action;
    if (!target || !action || (target as HTMLButtonElement).disabled) return;
    if (!busy || action === "step") void act[action]?.(target.dataset, target);
  });
  // Typing changes the draft in place, so the field keeps its focus.
  for (const type of ["input", "change"]) {
    slot("doc").addEventListener(type, (event) => {
      const control = event.target as HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
      if (pane.kind === "compare") {
        const s = pane.s;
        if (control.dataset.typeField !== undefined) s.typed[control.dataset.typeField] = control.value;
        else if (control.dataset.jsonText !== undefined) s.text = control.value;
        else if (control.dataset.chooseReading !== undefined && type === "change") {
          chooseReading(s, Number(control.value));
          render();
        }
        return;
      }
      if (pane.kind !== "line") return;
      pane.form.type(control as HTMLInputElement);
      const sum = slot("sum");
      if (sum) sum.innerHTML = sumHtml(pane.form.draft);
    });
  }
  view.addEventListener("keydown", async (event) => {
    if (pane.kind !== "line") return;
    if (event.key === "Enter" && (event.target as HTMLElement).matches("input.ui-field")) {
      event.preventDefault();
      void saveForm();
    } else if (event.key === "Escape") {
      event.preventDefault();
      if (await mayLeave()) void act.cancel({});
    }
  });

  void load();
  void loadPicture();
  if (!waitingIds().length) void loadReceipts().then(() => !closed && pane.kind === "receipt" && render()).catch(() => {});
  const clock = window.setInterval(() => {
    if (receipt?.uploadStatus === 4 && !busy) void load();
  }, READING_MS);
  return () => {
    closed = true;
    window.clearInterval(clock);
    for (const undo of fields.splice(0)) undo();
    release?.();
    unzoom?.();
    disposeChanges?.();
  };
}
