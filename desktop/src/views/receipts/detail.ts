import { formatAddress, goTo } from "../../lib/address";
import { api, type AiProposals, type MatchingLine, type MatchingPage, type Receipt, type ReceiptEffect, type StoreDetails } from "../../lib/api";
import { el, escapeHtml, formatEpoch } from "../../lib/dom";
import { guardForm, mayLeave } from "../../lib/leave";
import { toast } from "../../lib/overlay";
import { changed, chosenSum, compare, describe, droppedLines, merged, type Column, type Comparison, type Group } from "../../lib/receiptCompare";
import { attemptSummary, betterModelOffer, effectSentence, failedChecks, missingSentence, openTarget, otherReadings, readingNote, recommendationSentence, splitEffects } from "../../lib/receiptPage";
import { productState } from "../../lib/products";
import { addressLine, readReading, type Reading } from "../../lib/receiptReading";
import { changesMade, decidedBy, receiptSteps } from "../../lib/receiptSteps";
import { ingredientsAtom } from "../../lib/stores";
import { listState } from "../../ui/listState";
import { button, emptyList, errorText, facts, notice, path, problem, section, type ButtonSpec } from "../../ui/parts";
import { askFields } from "../../ui/picker";
import { afterThis, headHtml, jsonHtml, placeIn, rememberedView, rememberView, stepsHtml, switchHtml } from "../../ui/review";
import { editRows, lineFields, readingForm, startCorrection, sumHtml, type Corrector } from "./correct";
import { confirmReceipt, deleteReceipt, loadReceipts, readAgain, reopenReceipt, waitingIds } from "./data";
import { money, receiptDay, receiptName } from "./list";
import { loadIngredients, loadStores, newIngredient, pickIngredient, pickStore, pickTransaction } from "./pickers";

const VIEWS: [string, string][] = [["picture", "Picture"], ["json", "Raw JSON"], ["both", "Both"]];
const READING_MS = 3000;

/** What the page shows beside the picture. */
type Pane =
  | { kind: "receipt" }
  | { kind: "line"; line: number; form: Corrector }
  | { kind: "all"; form: Corrector }
  | { kind: "history" }
  | { kind: "compare"; cmp: Comparison; base: string; showSame: boolean };

/** One receipt, in the paper's own order: what is decided, by whom, and what is left.
 *  The server decides everything (`maia::matching`); this shows it and sends the
 *  user's choices back. */
export function mountReceiptDetail(root: HTMLElement, id: string): () => void {
  let receipt: Receipt | null = null;
  /** What was matched; null while the server does not say. */
  let page: MatchingPage | null = null;
  let offline = "";
  let pane: Pane = { kind: "receipt" };
  let proposals: AiProposals | null = null;
  /** The model the proposals came from, and any that failed first. */
  let proposedBy = "";
  let proposalModel: string | null = null;
  let stores: StoreDetails[] = [];
  let showUndone = false;
  let busy = "";
  let failure = "";
  let closed = false;
  let release: (() => void) | null = null;
  let look = rememberedView("receipt", VIEWS.map(([v]) => v), "picture");

  const view = el(`
    <div class="rv-page">
      <header data-slot="head"></header>
      <div data-slot="steps"></div>
      <div class="rv-notes" data-slot="notes" aria-live="polite"></div>
      <div class="rv-body">
        <aside class="rv-source" aria-label="The receipt as it came"><div class="rv-picture" data-slot="picture"><small>Loading the picture</small></div><pre class="rv-json" data-slot="json"></pre></aside>
        <div class="rv-doc" data-slot="doc"></div>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;

  // ---- Drawing ----

  const render = (): void => {
    if (!receipt) return;
    slot("head").innerHTML = head(receipt);
    slot("steps").innerHTML = stepsHtml(receiptSteps(receipt, page));
    renderNotes();
    renderSource();
    const doc = slot("doc");
    const top = doc.scrollTop;
    doc.innerHTML =
      pane.kind === "history"
        ? historyHtml()
        : pane.kind === "all"
          ? readingForm(pane.form.draft)
          : pane.kind === "compare"
            ? compareHtml(pane.cmp, pane.showSame)
            : receiptHtml(receipt);
    doc.scrollTop = top;
  };

  const renderNotes = (): void => {
    const checks = receipt?.confirmedAt ? [] : failedChecks(page?.checks);
    const missing = receipt?.confirmedAt || receipt?.uploadStatus === 4 ? "" : missingSentence(page);
    slot("notes").innerHTML = [
      failure ? problem(failure) : "",
      offline ? problem(`Only what was read is shown, and nothing can be changed: ${offline}`) : "",
      readingNote(page?.readState?.state, page?.readState?.requestedModel ?? null) ? notice(`<span>${escapeHtml(readingNote(page?.readState?.state, page?.readState?.requestedModel ?? null))}</span>`) : "",
      missing ? notice(`<span>${escapeHtml(missing)}</span>`) : "",
      checks.length ? notice(`<span>${checks.map(escapeHtml).join("<br>")}</span>`) : "",
      proposals ? notice(`<span>Proposals from ${escapeHtml(proposedBy)}. Nothing changes until you accept one.</span>`) : "",
      busy ? `<small>${escapeHtml(busy)}</small>` : "",
    ].join("");
  };

  const renderSource = (): void => {
    (view.querySelector(".rv-source") as HTMLElement).setAttribute("data-look", look);
    slot("picture").hidden = look === "json";
    slot("json").hidden = look === "picture";
    if (look === "picture") return;
    let raw: unknown = null;
    try {
      raw = JSON.parse(receipt?.parsedJson ?? "null");
    } catch {
      raw = receipt?.parsedJson;
    }
    slot("json").innerHTML = raw === null ? "<span>Nothing was read yet</span>" : jsonHtml(raw, "items", pane.kind === "line" ? pane.line : null);
    const marks = slot("json").querySelectorAll("mark");
    marks[Math.floor(marks.length / 2)]?.scrollIntoView({ block: "center" });
  };

  const head = (r: Receipt): string => {
    const { place, previous, next } = placeIn(id, waitingIds(), listState("receipts").order);
    const locked = !!r.confirmedAt;
    const reading = r.uploadStatus === 4;
    const stored = !!(r.remotePath || r.archivedPath);
    const toggle = (label: string, action: string, on: boolean, hint: string): ButtonSpec => ({ label, action, hint, ...(on ? { data: { on: "true" } } : {}) });
    const main: ButtonSpec[] =
      pane.kind === "all"
        ? [{ label: "Cancel", action: "cancel", hint: "Leave the form without saving." }, { label: "Save", kind: "main", action: "save", hint: "Save your corrections to the reading. Prices, dates and the shop follow, and the rules look for the transaction again." }]
        : pane.kind === "compare"
          ? [{ label: "Cancel", action: "cancel", hint: "Leave the comparison without saving." }, { label: "Save merge", kind: "main", action: "save-merge", hint: "Save the fields and lines you picked as a correction of the reading." }]
        : locked
          ? [{ label: "Reopen", action: "reopen", hint: "Unlock the receipt to change it again. Its picture moves back out of the archive." }]
          : r.parsed
            ? [{ label: place ? "Confirm and next" : "Confirm", kind: "main", action: "confirm", disabled: reading, hint: `Use once the shop, lines and payment look right. Locks the receipt and files its picture${place ? ", then opens the next receipt that needs you" : ""}. Reopen undoes it.` }]
            : stored
              ? [{ label: "Read", kind: "main", action: "read", disabled: reading, hint: "Send the picture to the model to read the shop, date, lines and total." }]
              : [];
    const can = !locked && !reading && !offline;
    return headHtml({
      list: "Receipts",
      href: formatAddress({ view: "receipts", item: null }),
      title: [receiptName(r), receiptDay(r)].filter(Boolean).join(", "),
      place,
      previous,
      next,
      main,
      view: switchHtml("look", VIEWS, look, "What came in"),
      actions: [
        ...(r.parsed && can && stored ? [{ label: "Read again", action: "read", hint: "Read the picture again from scratch. Use when the reading looks wrong in many places. It replaces your corrections, after asking." }] : []),
        ...(r.parsed && can && stored && betterModelOffer(page) ? [{ label: betterModelOffer(page)!, action: "read-better", hint: "Read it with a stronger model. Use when lines, the total or the shop are missing. The new reading replaces the current one only if it misses less and you have not corrected it; otherwise pick from it in Compare readings." }] : []),
        ...(r.parsed && can && otherReadings(page) ? [toggle("Compare readings", "compare", pane.kind === "compare", "Put every reading side by side and pick the right value field by field and line by line. Use after reading it with another model.")] : []),
        ...(page?.read && can
          ? [
              { label: "Match again", action: "rematch", hint: "Run the rules again for the shop, the transaction and the lines. Use after importing a statement or adding ingredients or shops. Nothing you chose is changed." },
              proposals
                ? { label: "Accept all", action: "accept-all", hint: "Apply every AI proposal shown below. Check them first: each one can be undone from History." }
                : { label: "Ask AI", action: "assist", hint: "Ask the model to propose the shop, the transaction and an ingredient for each line. Use when the rules left things open. Nothing is applied until you accept it." },
            ]
          : []),
        ...(r.parsed && can ? [toggle("Edit everything", "edit-all", pane.kind === "all", "Correct what was read: shop, date, total, payment and every line. Use when the model misread something.")] : []),
        ...(page ? [toggle(`History, ${changesMade(page.effects)}`, "history", pane.kind === "history", "What this receipt changed (prices, learned names, shops, links), each one to open, edit or undo, and every time it was read.")] : []),
        { label: "Delete", kind: "danger", action: "delete", hint: "Delete the receipt and its picture, for a duplicate or a picture that isn't a receipt. The transaction stays; you choose which prices and names to undo." },
      ],
    });
  };

  // ---- The receipt ----

  const locked = (): boolean => !!receipt?.confirmedAt || receipt?.uploadStatus === 4 || !page;

  const fact = (label: string, value: string, note: string, who: string, actions: ButtonSpec[], more = "", left = false): string =>
    `<div class="rv-fact${left ? " rv-left" : ""}"><small>${escapeHtml(label)}</small><div><p>${escapeHtml(value)}</p>${note ? `<small>${escapeHtml(note)}</small>` : ""}</div><span class="rv-who">${left ? `<span class="ui-state-waiting">Left</span>` : escapeHtml(who)}</span><div class="ui-actions">${actions.map(button).join("")}</div>${more ? `<div class="rv-more">${more}</div>` : ""}</div>`;

  const ai = (confidence: number, reason: string, accept: ButtonSpec | null): string =>
    `<small>AI, ${Math.round(confidence * 100)}% sure: ${escapeHtml(reason)}</small>${accept ? button(accept) : ""}`;

  const receiptHtml = (r: Receipt): string => {
    const reading = readReading(r.parsedJson);
    if (!reading) return `${emptyList(r.uploadStatus === 4 ? "Being read" : "Not read yet", r.uploadStatus === 4 ? "It shows up here as soon as the model is done." : (r.parseError ?? "Read it, and what it says shows up here."))}${fileHtml(r)}`;
    const edit: ButtonSpec[] = locked() ? [] : [{ label: "Edit", action: "edit-all" }];
    return `
      ${shopHtml(reading)}
      ${fact("Date", longDay(reading) || "Not read", "", r.corrected ? "Corrected" : "Read", edit, "", !receiptDay(r))}
      ${linesHtml(reading)}
      ${fact("Total", reading.total === null ? "Not read" : money(reading.total, reading.currency), "", r.corrected ? "Corrected" : "Read", edit)}
      ${paidHtml(reading)}
      ${alsoHtml(reading)}
      ${fileHtml(r)}`;
  };

  const longDay = (reading: Reading): string => {
    const date = new Date(`${reading.date?.slice(0, 10)}T12:00:00`);
    return Number.isNaN(date.getTime()) ? (reading.date ?? "") : date.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  };

  const shopHtml = (reading: Reading): string => {
    const s = page?.store;
    if (!page) return fact("Shop", reading.merchant ?? "Not read", addressLine(reading), "Read", []);
    const open: ButtonSpec[] = s ? [{ label: "Open", action: "open", data: { view: "stores", id: s.id }, hint: "Go to this shop's page: its identifiers and every receipt from it." }] : [];
    const actions = locked()
      ? open
      : s
        ? [
            { label: "Change", action: "pick-store", hint: "Put the receipt on another shop. Use when the rules chose the wrong one; they won't choose it again for this receipt." },
            { label: "Rename", action: "rename", hint: "Rename the shop everywhere, not only on this receipt." },
            ...open,
          ]
        : [{ label: "Choose", action: "pick-store", hint: "Pick the shop from your list, or create it from what the receipt says. Later receipts with the same name or tax number find it by themselves." }];
    const hints = locked()
      ? []
      : page.recommendations.map((rec) => {
          const act: ButtonSpec =
            rec.kind === "rename"
              ? { label: `Rename to “${rec.proposed}”`, action: "rename-to", data: { store: rec.storeId, name: rec.proposed }, hint: "The shop is named only by its brand; give it the name that tells this country's chain apart." }
              : rec.kind === "sameStore"
                ? { label: "This is it", action: "store", data: { store: rec.store.id }, hint: "Put the receipt on this shop. Its name is learned, so the next receipt finds it by itself." }
                : { label: "Create it", action: "create-store", data: { name: rec.proposed }, hint: "No shop fits; create one filled in with what the receipt says about it." };
          return `<small>${escapeHtml(recommendationSentence(rec))}</small>${button(act)}`;
        });
    const p = proposals?.store;
    if (p && !(p.storeId && p.storeId === s?.id)) {
      const name = p.storeId ? (stores.find((x) => x.id === p.storeId)?.name ?? "this shop") : p.newName;
      hints.push(ai(p.confidence, p.reason, name ? { label: p.storeId ? `Accept ${name}` : `Create ${name}`, action: p.storeId ? "ai-store" : "ai-new-store", data: { store: p.storeId ?? "", name }, hint: "Take the AI's proposal, as if you had chosen it. It can be undone from History." } : null));
    }
    const about = s ? [s.legalName, s.city, s.country, s.taxId ? `${(s.taxIdKind ?? "tax").toUpperCase()} ${s.taxId}` : ""].filter(Boolean).join(", ") : `The receipt says ${reading.merchant ?? "nothing"}`;
    return fact("Shop", s?.name ?? "Not known yet", about, decidedBy(page.storeSource), actions, hints.join(""), !s && !receipt?.confirmedAt);
  };

  const paidHtml = (reading: Reading): string => {
    const how = [reading.paymentMethod, reading.cardLast4 ? `card ${reading.cardLast4}` : ""].filter(Boolean).join(", ");
    if (!page) return fact("Payment", how || "Not read", "", "Read", []);
    const linked = page.transactionId;
    // A confirmed receipt without a payment can still be given one.
    const may = receipt?.uploadStatus !== 4 && (!receipt?.confirmedAt || !linked);
    const open: ButtonSpec[] = linked ? [{ label: "Open", action: "open", data: { view: "transactions", id: linked }, hint: "Go to the bank transaction this receipt is linked to." }] : [];
    const actions = !may
      ? open
      : linked
        ? [
            { label: "Change", action: "pick-transaction", hint: "Link the receipt to another transaction. Use when the rules picked the wrong one; they won't pick it again." },
            { label: "Unlink", action: "unlink", hint: "Take the link off. The transaction stays. Use for a cash receipt linked by mistake." },
            ...open,
          ]
        : [{ label: "Search", action: "pick-transaction", hint: "Find the transaction yourself among every expense. Use when the amount or day differs, as with a tip or another currency." }];
    const hints = linked || !may
      ? []
      : page.transactionCandidates
          .filter((c) => !c.rejected)
          .slice(0, 4)
          .map((c) => {
            const why = [c.exactAmount ? "same amount" : "", c.cardMatch ? "same card" : "", c.merchantMatch ? "same shop" : ""].filter(Boolean).join(", ");
            const label = `${c.label}, ${new Date(c.date).toLocaleDateString()}, ${money(c.amount, c.currencyCode)}`;
            return `${button({ label, action: "link", data: { transaction: c.transactionId }, hint: "Link the receipt to this transaction." })}<small>${escapeHtml([c.accountName, why].filter(Boolean).join(": "))}</small>`;
          });
    const p = proposals?.transaction;
    if (p?.transactionId && p.transactionId !== linked && may) hints.push(ai(p.confidence, p.reason, { label: "Accept", action: "ai-link", data: { transaction: p.transactionId }, hint: "Link the transaction the AI proposes. It can be undone from History." }));
    const label = page.effects.find((e) => e.kind === "transaction_linked" && e.undoneAt === null && e.targetId === linked)?.targetLabel;
    const cash = reading.paymentMethod === "cash";
    const about = linked ? (how ? `The receipt says ${how}` : "") : cash ? "Paid in cash: there is no transaction to wait for." : "Paid in cash, or its statement is not in yet? Then it can stay open.";
    return fact("Payment", linked ? (label ?? "Linked") : "No transaction yet", about, decidedBy(page.linkSource), actions, hints.join(""), !linked && !receipt?.confirmedAt);
  };

  const quantity = (l: Pick<MatchingLine, "quantity" | "unit">): string => (l.quantity === null ? "" : `${l.quantity}${l.unit ? ` ${l.unit}` : ""}`);

  /** The product the line is, linked, with what it still needs. A confirmed
   *  receipt's products are filled in there. */
  const productLink = (l: MatchingLine): string => {
    if (!l.product) return "";
    const s = productState({ ...l.product, ingredientName: l.matched?.ingredientName ?? null });
    const words = s.state === "waiting" ? s.words.toLowerCase() : "product";
    return ` <a class="ui-link rv-quiet" href="${escapeHtml(formatAddress({ view: "products", item: l.product.id }))}" title="Open the product: what this line is at this shop, every receipt it is on, and where each value came from">${escapeHtml(words)}</a>`;
  };

  const lineHtml = (l: MatchingLine): string => {
    if (pane.kind === "line" && pane.line === l.line) return lineEditor(l, pane.form);
    const product = l.kind === "product";
    const left = product && !l.matched && !receipt?.confirmedAt;
    const choice = !product
      ? `<span class="rv-quiet">${escapeHtml(l.kind)}</span>`
      : `<button type="button" class="rv-pick" data-action="pick-ingredient" data-line="${l.line}"${locked() ? " disabled" : ""} aria-label="Ingredient of ${escapeHtml(l.name)}" title="${locked() ? "" : "Choose the ingredient this line is. Its price is recorded, and the name is learned for this shop, so the next receipt matches it by itself."}">${escapeHtml(l.matched?.ingredientName ?? (locked() ? "None" : "Choose"))}</button>`;
    const p = proposals?.lines.find((x) => x.line === l.line);
    let offer = "";
    if (p && !locked() && !(l.matched && l.matched.ingredientId === p.ingredientId)) {
      const name = p.ingredientId ? ((ingredientsAtom.get().items as { id: string; name: string }[]).find((i) => i.id === p.ingredientId)?.name ?? "this one") : p.newIngredientName;
      offer = ai(p.confidence, p.notAProduct ? `not a product. ${p.reason}` : p.reason, name && !p.notAProduct ? { label: p.ingredientId ? `Accept ${name}` : `Create ${name}`, action: p.ingredientId ? "ai-line" : "ai-new-line", data: { line: String(l.line), ingredient: p.ingredientId ?? "", name }, hint: p.ingredientId ? "Match the line to the ingredient the AI proposes and record its price." : "Create the ingredient the AI proposes, then match the line to it." } : null);
    } else if (left && !locked() && l.candidates.length) {
      offer = l.candidates.slice(0, 3).map((c) => button({ label: c.name, action: "match", data: { line: String(l.line), ingredient: c.id }, hint: "A likely ingredient by name or code. Match the line to it and record its price." })).join("");
    }
    return `<tr class="${left ? "rv-left" : ""}${product ? "" : " rv-quiet"}">
        <td><strong class="font-medium">${escapeHtml(l.name)}</strong> <span class="rv-quiet">${escapeHtml(quantity(l))}</span>${productLink(l)}${offer ? `<div class="rv-more">${offer}</div>` : ""}</td>
        <td class="rv-choice">${choice}</td>
        <td class="rv-who rv-hide-narrow">${left ? `<span class="ui-state-waiting">Left</span>` : escapeHtml(decidedBy(l.matched?.source ?? null, true))}</td>
        <td class="ui-number">${escapeHtml(money(l.price, l.currency === readReading(receipt?.parsedJson ?? null)?.currency ? "" : l.currency))}</td>
        <td class="ui-number">${locked() ? "" : button({ label: "Edit", action: "edit-line", data: { line: String(l.line) }, hint: "Correct this line's name, quantity or price, choose its ingredient, or remove it." })}</td>
      </tr>`;
  };

  const lineEditor = (l: MatchingLine, form: Corrector): string => {
    const i = form.draft.lines.findIndex((x) => x.from === l.line);
    if (i < 0) return "";
    const line = String(l.line);
    const choices = l.candidates.slice(0, 3).filter((c) => c.id !== l.matched?.ingredientId).map((c) => button({ label: c.name, action: "match", data: { line, ingredient: c.id }, hint: "A likely ingredient by name or code. Match the line to it." }));
    return `<tr class="rv-left"><td colspan="5">
        <div class="rv-edit">${lineFields(form.draft, i)}</div>
        <div class="rv-more"><small>Ingredient: ${escapeHtml(l.matched ? `${l.matched.ingredientName}, ${decidedBy(l.matched.source, true).toLowerCase()}` : "none")}</small>${choices.join("")}${button({ label: "Search", action: "pick-ingredient", data: { line }, hint: "Find the ingredient among all of them." })}${button({ label: "New ingredient", action: "new-ingredient", data: { line, name: l.name }, hint: "The product isn't in your ingredients yet: create it, then match the line to it." })}${l.matched ? button({ label: "No ingredient", action: "unmatch", data: { line }, hint: "Take the ingredient off this line, drop its price and forget the learned name. Use for a wrong match, or a line that isn't food." }) : ""}
        <span class="rv-space"></span>${button({ label: "Remove line", kind: "danger", action: "drop-line", hint: "Take the line out of the reading, for something the model made up or read twice. Its price goes too." })}${button({ label: "Cancel", action: "cancel", hint: "Close the line without saving." })}${button({ label: "Save", kind: "main", action: "save", hint: "Save the corrected line. A matched line keeps its ingredient and its price is recorded again." })}</div>
        <p class="rv-sum" data-slot="sum" aria-live="polite">${sumHtml(form.draft)}</p>
      </td></tr>`;
  };

  const linesHtml = (reading: Reading): string => {
    const lines: MatchingLine[] = page?.read
      ? page.lines
      : reading.items.map((it, line) => ({ line, name: it.name, kind: it.kind, quantity: it.quantity, unit: it.unit, price: it.price, currency: it.currency, matched: null, candidates: [] }));
    if (!lines.length) return "";
    return `<table class="rv-lines"><thead><tr><th>Line</th><th>Ingredient</th><th class="rv-hide-narrow">Decided by</th><th class="ui-number">Price</th><th><span class="sr-only">Edit</span></th></tr></thead><tbody>${lines.map(lineHtml).join("")}</tbody></table>`;
  };

  /** The rest of what is printed on it. */
  const alsoHtml = (r: Reading): string =>
    section(
      "Also on the receipt",
      facts([
        ["Brand", r.brand],
        ["Issued by", r.merchant],
        ["Tax number", r.taxId ? `${r.taxIdKind ? `${r.taxIdKind.toUpperCase()} ` : ""}${r.taxId}` : null],
        ["VAT number", r.vatNumber],
        ["Address", addressLine(r)],
        ["Branch", r.branch],
        ["Website", r.website],
        ["Receipt number", r.receiptNumber],
        ["Paid by", [r.paymentMethod, r.cardLast4 ? `card ${r.cardLast4}` : ""].filter(Boolean).join(", ")],
        ["Loyalty", r.loyalty],
        ["Subtotal", r.subtotal === null ? null : money(r.subtotal, r.currency)],
        ["VAT", r.vat.map((v) => `${v.rate}%: ${money(v.amount)}${v.base === null ? "" : ` on ${money(v.base)}`}`).join(", ")],
        ["Discounts", r.discounts.map((d) => `${d.description} −${money(d.amount)}`).join(", ")],
      ]),
    );

  const fileHtml = (r: Receipt): string =>
    section("File", facts([["Sent", formatEpoch(r.createdAt)], ["Archived as", r.archivedPath], ["Stored as", r.remotePath], ["On the phone", r.localPath], ["Id", r.id]]));

  // ---- History ----

  const effectHtml = (e: ReceiptEffect): string => {
    const target = openTarget(e);
    const can = e.undoneAt === null && !locked();
    const gone = !e.targetLive && !e.targetTable.endsWith("aliases");
    const actions: ButtonSpec[] = [
      ...(target ? [{ label: "Open", action: "open", data: { view: target.view, id: target.id }, hint: "Go to what this changed." }] : []),
      ...(can
        ? [
            { label: "Edit", action: "edit-effect", data: { effect: e.id }, hint: "Change what was decided here, such as another ingredient or transaction." },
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
    return `${section("What this receipt changed", made + back)}${attempts.length ? section("Each time it was read", `<table class="rv-lines"><tbody>${attempts.join("")}</tbody></table>`) : ""}`;
  };

  // ---- Comparing readings ----

  const cellButton = (label: string, picked: boolean, data: Record<string, string>, disabled = false): string =>
    `<button type="button" class="rv-cell" data-action="${data.action}"${Object.entries(data)
      .filter(([k]) => k !== "action")
      .map(([k, v]) => ` data-${k}="${escapeHtml(v)}"`)
      .join("")} aria-pressed="${picked}"${disabled ? " disabled" : ""}>${escapeHtml(label)}</button>`;

  const compareHead = (cmp: Comparison, first: string, extra = ""): string =>
    `<thead><tr><th>${escapeHtml(first)}</th>${cmp.columns.map((c) => `<th>${escapeHtml(c.label)}<br><small class="rv-quiet">${escapeHtml(c.note)}</small></th>`).join("")}${extra}</tr></thead>`;

  const groupHtml = (cmp: Comparison, group: Group, title: string): string => {
    const rows = cmp[group];
    if (!rows.length) return "";
    const body = rows
      .map((row, i) => {
        const cells = cmp.columns
          .map((_, col) => {
            const at = row.cells[col];
            const raw = at === null ? undefined : (cmp.columns[col].raw[group] as Record<string, unknown>[])[at];
            return `<td>${raw ? cellButton(describe(group, raw), row.pick === col, { action: "pick-row", group, row: String(i), col: String(col) }) : `<span class="rv-quiet">—</span>`}</td>`;
          })
          .join("");
        const out = cellButton("Leave out", row.pick === null, { action: "pick-row", group, row: String(i), col: "" });
        return `<tr class="${row.same ? "" : "rv-differs"}"><th>${i + 1}</th>${cells}<td>${out}</td></tr>`;
      })
      .join("");
    return section(title, `<table class="rv-lines rv-compare">${compareHead(cmp, "", "<th><span class=\"sr-only\">Leave out</span></th>")}<tbody>${body}</tbody></table>`);
  };

  const compareHtml = (cmp: Comparison, showSame: boolean): string => {
    const shown = cmp.fields.filter((f) => showSame || !f.same);
    const agree = cmp.fields.length - cmp.fields.filter((f) => !f.same).length;
    const fieldRows = shown
      .map((f) => {
        const cells = f.values
          .map((v, col) => `<td>${cellButton(v ?? "—", f.pick === col, { action: "pick-field", key: f.key, col: String(col) }, v === null && f.values.some((x) => x !== null))}</td>`)
          .join("");
        return `<tr class="${f.same ? "" : "rv-differs"}"><th>${escapeHtml(f.label)}</th>${cells}</tr>`;
      })
      .join("");
    const sameToggle = agree ? `<div class="ui-actions">${button({ label: showSame ? "Hide the fields that agree" : `Show the ${agree} that agree`, action: "show-same" })}</div>` : "";
    const sum = chosenSum(cmp);
    const lost = droppedLines(cmp).filter((line) => page?.lines.some((l) => l.line === line && l.matched)).length;
    const sumText = sum.total === null ? "No total kept" : `Lines kept: ${money(sum.lines)}; total kept: ${money(sum.total)}${sum.agree ? ", they agree" : ", they do not agree"}`;
    return `
      <p class="rv-quiet">Pick what to keep from each reading. Saving keeps your choice as a correction of the current reading; the readings themselves stay as they were.</p>
      ${section("Fields", `<table class="rv-lines rv-compare">${compareHead(cmp, "Field")}<tbody>${fieldRows || `<tr><td colspan="${cmp.columns.length + 1}" class="rv-quiet">Every field agrees.</td></tr>`}</tbody></table>${sameToggle}`)}
      ${groupHtml(cmp, "items", "Lines")}
      ${groupHtml(cmp, "vat", "VAT")}
      ${groupHtml(cmp, "discounts", "Discounts")}
      <p class="rv-sum" aria-live="polite">${escapeHtml(sumText)}${lost ? `<br><span class="ui-state-waiting">${lost} line${lost === 1 ? "" : "s"} left out had an ingredient; that match goes too.</span>` : ""}</p>`;
  };

  /** Lays the current reading beside the other models' readings. */
  const openCompare = async (): Promise<void> => {
    if (!receipt?.parsedJson || !(await mayLeave())) return;
    const base = receipt.parsedJson;
    await during("Loading the readings", async () => {
      const res = await api.receiptReadings(id);
      if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
      const current: Column = { key: "current", label: page?.readBy ?? "Current reading", note: receipt?.corrected ? "current, with your corrections" : "current", raw: JSON.parse(base) };
      const seen = new Set([JSON.stringify(current.raw)]);
      const others: Column[] = [];
      for (const a of res.data.readings) {
        if (a.outcome !== "ok" || !a.parsed) continue;
        const text = JSON.stringify(a.parsed);
        if (seen.has(text)) continue;
        seen.add(text);
        others.push({ key: a.id, label: `${a.modelId} (${a.model})`, note: formatEpoch(a.createdAt), raw: a.parsed });
      }
      if (!others.length) {
        toast("Every reading says the same as the current one", "ok");
        return false;
      }
      closeForm();
      pane = { kind: "compare", cmp: compare([current, ...others]), base, showSame: false };
      const cmp = pane.cmp;
      release = guardForm(() => changed(cmp));
      return false;
    });
  };

  const saveMerge = async (): Promise<boolean> => {
    if (pane.kind !== "compare") return true;
    const { cmp, base } = pane;
    if (!changed(cmp)) {
      closeForm();
      render();
      return true;
    }
    return during("Saving the merge", async () => {
      const { reading, from } = merged(cmp);
      const res = await api.matchingRequest("PUT", at("/reading"), { base, reading, from });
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
      box.innerHTML = `<button type="button" data-action="zoom" aria-label="Enlarge the picture"><img src="${src}" alt="The receipt" /></button><small>Click to enlarge</small>`;
    } catch (e) {
      if (!closed) box.innerHTML = `<small>The picture cannot be shown: ${escapeHtml(errorText(e))}</small>`;
    }
  };

  // ---- Changing ----

  /** An answer missing a list is read as an empty one, so the page still draws. */
  const whole = (p: MatchingPage): MatchingPage => ({ ...p, lines: p.lines ?? [], effects: p.effects ?? [], recommendations: p.recommendations ?? [], transactionCandidates: p.transactionCandidates ?? [], checks: p.checks ?? [] });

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

  /** An accepted proposal carries its model, so the change is filed under it. */
  const by = (source: "manual" | "ai") => (source === "ai" ? { source, model: proposalModel } : { source });
  const linkTo = (transactionId: string, source: "manual" | "ai" = "manual") => send("Linking the payment", "PUT", at("/transaction"), { transactionId, ...by(source) });
  const chooseStore = (storeId: string, source: "manual" | "ai" = "manual") => send("Setting the shop", "PUT", at("/store"), { storeId, ...by(source) });
  const matchLine = (line: number, ingredientId: string, extra: object = {}, source: "manual" | "ai" = "manual") => send("Matching the line", "PUT", at(`/lines/${line}`), { ingredientId, ...by(source), ...extra });

  const closeForm = (): void => {
    release?.();
    release = null;
    if (pane.kind === "line" || pane.kind === "all" || pane.kind === "compare") pane = { kind: "receipt" };
  };

  const openForm = async (line: number | null): Promise<void> => {
    if (!receipt?.parsedJson || !(await mayLeave())) return;
    closeForm();
    const form = startCorrection(id, receipt.parsedJson);
    if (!form) return toast("This reading cannot be edited: it is not readable. Read the receipt again.", "err");
    pane = line === null ? { kind: "all", form } : { kind: "line", line, form };
    release = guardForm(form.changed);
    failure = "";
    render();
    slot("doc").querySelector<HTMLElement>(".rv-edit .ui-field")?.focus();
  };

  /** Saves the open form, if it changed anything; false keeps it open. */
  const saveForm = async (): Promise<boolean> => {
    if (pane.kind !== "line" && pane.kind !== "all") return true;
    const { form } = pane;
    if (!form.changed()) {
      closeForm();
      render();
      return true;
    }
    return during("Saving the correction", async () => {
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

  const assist = (): Promise<boolean> =>
    during("Asking the AI", async () => {
      [stores] = await Promise.all([loadStores(), loadIngredients()]);
      const res = await api.matchingRequest<{ proposals: AiProposals; model: string; attempts: { model: string; error: string }[] }>("POST", at("/assist"));
      if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
      const p = res.data.proposals;
      const tried = (res.data.attempts ?? []).map((a) => `${a.model} failed`).join(", ");
      proposalModel = res.data.model ?? null;
      proposedBy = [proposalModel ?? "the AI", tried].filter(Boolean).join(", after ");
      const any = p.store || p.transaction || p.lines.length;
      proposals = any ? p : null;
      if (!any) toast("The AI had nothing to add", "ok");
      return false;
    });

  const acceptAll = async (): Promise<void> => {
    const p = proposals;
    if (!p || !page) return;
    if (p.store?.storeId && p.store.storeId !== page.store?.id) await chooseStore(p.store.storeId, "ai");
    else if (!page.store && p.store?.newName) await send("Creating the shop", "POST", at("/store"), { name: p.store.newName, ...by("ai") });
    if (p.transaction?.transactionId && p.transaction.transactionId !== page.transactionId) await linkTo(p.transaction.transactionId, "ai");
    for (const l of p.lines) {
      const current = page.lines.find((x) => x.line === l.line);
      if (l.ingredientId && current?.matched?.ingredientId !== l.ingredientId) await matchLine(l.line, l.ingredientId, {}, "ai");
    }
    if (!failure) proposals = null;
    render();
  };

  const rename = async (storeId: string, current: string): Promise<void> => {
    await askFields("Rename the shop", "Everywhere, not only on this receipt.", [{ name: "name", label: "Name", value: current, required: true }], "Rename", async (v) => {
      if (v.name === current) return;
      const res = await api.matchingRequest("PUT", `/stores/${encodeURIComponent(storeId)}/name`, { name: v.name, receiptId: id });
      if (!res.success) throw new Error(res.error ?? "The shop was not renamed");
      await load();
    });
  };

  const chooseIngredient = async (line: number): Promise<void> => {
    const l = page?.lines.find((x) => x.line === line);
    const picked = l && (await pickIngredient(l));
    if (picked && (await saveForm())) await matchLine(line, picked.id, picked.packageGrams ? { packageGrams: picked.packageGrams } : {});
  };

  const createIngredient = async (line: number, name: string, source: "manual" | "ai"): Promise<void> => {
    const made = await newIngredient(name);
    if (made && (await saveForm())) await matchLine(line, made, {}, source);
  };

  const editEffect = async (e: ReceiptEffect): Promise<unknown> => {
    if (e.kind === "transaction_linked") return act["pick-transaction"]({});
    if ((e.kind === "price_recorded" || e.kind === "product_alias_learned") && e.line !== null) return chooseIngredient(e.line);
    if (e.kind === "store_renamed") return rename(e.targetId, String(e.after.name ?? ""));
    return act["pick-store"]({});
  };

  const leaveTo = (next: string | null): void => {
    if (next) goTo("receipts", next);
    else goTo("receipts");
  };

  const act: Record<string, (d: DOMStringMap) => unknown> = {
    step: (d) => d.to && goTo("receipts", d.to),
    look: (d) => {
      look = d.value!;
      rememberView("receipt", look);
      render();
    },
    zoom: () => {
      const src = slot("picture").querySelector("img")?.src;
      if (!src) return;
      const big = el(`<button type="button" class="rv-zoom" aria-label="Close the picture"><img src="${src}" alt="The receipt" /></button>`);
      big.addEventListener("click", () => big.remove());
      big.addEventListener("keydown", (e) => e.key === "Escape" && big.remove());
      document.body.append(big);
      big.focus();
    },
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
    read: async () => receipt && (await during("Sending it to the model", () => readAgain(receipt!))) && ((proposals = null), load()),
    "read-better": async () => {
      const sent = await during("Sending it to a better model", async () => {
        const res = await api.readWithBetterModel(id);
        if (!res.success) throw new Error(res.error ?? "the server refused");
        return true;
      });
      if (sent) {
        proposals = null;
        await load();
      }
    },
    compare: async () => {
      if (pane.kind === "compare") {
        if (await mayLeave()) {
          closeForm();
          render();
        }
        return;
      }
      await openCompare();
    },
    "pick-field": (d) => {
      if (pane.kind !== "compare") return;
      const f = pane.cmp.fields.find((x) => x.key === d.key);
      if (f) f.pick = Number(d.col);
      render();
    },
    "pick-row": (d) => {
      if (pane.kind !== "compare") return;
      const row = pane.cmp[d.group as Group][Number(d.row)];
      if (row) row.pick = d.col === "" ? null : Number(d.col);
      render();
    },
    "show-same": () => {
      if (pane.kind !== "compare") return;
      pane.showSame = !pane.showSame;
      render();
    },
    "save-merge": saveMerge,
    delete: async () => {
      const next = afterThis(id, waitingIds());
      const inQueue = waitingIds().includes(id);
      if (await during("Deleting", () => deleteReceipt(id))) leaveTo(inQueue ? next : null);
    },
    rematch: () => send("Matching again", "POST", at("/match")),
    assist,
    "accept-all": acceptAll,
    "edit-all": () => (pane.kind === "all" ? act.cancel({}) : openForm(null)),
    "edit-line": (d) => openForm(Number(d.line)),
    cancel: async () => {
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
    "ai-store": (d) => chooseStore(d.store!, "ai"),
    "ai-new-store": (d) => send("Creating the shop", "POST", at("/store"), { name: d.name, ...by("ai") }),
    "create-store": (d) =>
      askFields("New shop", "Filled in with what the receipt says about it.", [{ name: "name", label: "Name", value: d.name, required: true }], "Create", async (v) => {
        const res = await api.matchingRequest("POST", at("/store"), { name: v.name });
        if (!res.success) throw new Error(res.error ?? "The shop was not created");
        await load();
      }),
    rename: () => page?.store && rename(page.store.id, page.store.name),
    "rename-to": (d) => send("Renaming the shop", "PUT", `/stores/${encodeURIComponent(d.store!)}/name`, { name: d.name, receiptId: id }),
    "pick-transaction": async () => {
      const transaction = page && (await pickTransaction(page));
      if (transaction) await linkTo(transaction);
    },
    link: (d) => linkTo(d.transaction!),
    "ai-link": (d) => linkTo(d.transaction!, "ai"),
    unlink: () => send("Unlinking the payment", "DELETE", at("/transaction")),
    "pick-ingredient": (d) => chooseIngredient(Number(d.line)),
    match: async (d) => (await saveForm()) && matchLine(Number(d.line), d.ingredient!),
    unmatch: async (d) => (await saveForm()) && send("Taking the ingredient off", "DELETE", at(`/lines/${d.line}`)),
    "new-ingredient": (d) => createIngredient(Number(d.line), d.name ?? "", "manual"),
    "ai-line": (d) => matchLine(Number(d.line), d.ingredient!, {}, "ai"),
    "ai-new-line": (d) => createIngredient(Number(d.line), d.name ?? "", "ai"),
    "edit-effect": (d) => {
      const e = page?.effects.find((x) => x.id === d.effect);
      return e && editEffect(e);
    },
    undo: (d) => send("Undoing", "POST", at(`/effects/${encodeURIComponent(d.effect!)}/undo`)),
  };

  view.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-action]");
    const action = target?.dataset.action;
    if (!target || !action) return;
    if (pane.kind === "all" && editRows(pane.form.draft, action, Number(target.dataset.i))) {
      render();
      const { lines, discounts } = pane.form.draft;
      const added = action === "add-line" ? `lines.${lines.length - 1}.name` : action === "add-discount" ? `discounts.${discounts.length - 1}.description` : "";
      slot("doc").querySelector<HTMLElement>(`[data-path='${added}']`)?.focus();
      return;
    }
    if (!busy || ["step", "look", "zoom"].includes(action)) void act[action]?.(target.dataset);
  });
  // Typing changes the draft in place, so the field keeps its focus.
  for (const type of ["input", "change"]) {
    slot("doc").addEventListener(type, (event) => {
      if (pane.kind !== "line" && pane.kind !== "all") return;
      pane.form.type(event.target as HTMLInputElement);
      const sum = slot("sum");
      if (sum) sum.innerHTML = sumHtml(pane.form.draft);
    });
  }
  view.addEventListener("keydown", async (event) => {
    if (pane.kind !== "line" && pane.kind !== "all") return;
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
  void loadIngredients();
  if (!waitingIds().length) void loadReceipts().then(() => !closed && pane.kind === "receipt" && render()).catch(() => {});
  const clock = window.setInterval(() => {
    if (receipt?.uploadStatus === 4 && !busy) void load();
  }, READING_MS);
  return () => {
    closed = true;
    window.clearInterval(clock);
    release?.();
  };
}
