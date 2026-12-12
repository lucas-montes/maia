import { formatAddress, goTo } from "../../lib/address";
import { api, type MatchingLine, type MatchingPage, type Receipt, type ReceiptEffect, type StoreRecommendation } from "../../lib/api";
import { el, escapeHtml, formatEpoch } from "../../lib/dom";
import { guardForm, mayLeave } from "../../lib/leave";
import { confirmDialog, toast } from "../../lib/overlay";
import { categoryWords, productState } from "../../lib/products";
import { merged, mergeSources, withTyped, fromJsonText, type Column, type Group } from "../../lib/receiptCompare";
import { dateDoubt, paidWith, storeEnrichment, totals } from "../../lib/receiptFacts";
import type { Draft } from "../../lib/receiptEdit";
import { attemptSummary, betterModelOffer, effectSentence, failedChecks, missingSentence, openTarget, readingNote, recommendationSentence, splitEffects } from "../../lib/receiptPage";
import { addressLine, readReading, type Reading } from "../../lib/receiptReading";
import { changesMade, decidedBy } from "../../lib/receiptSteps";
import { listState } from "../../ui/listState";
import { button, emptyList, errorText, notice, path, problem, type ButtonSpec } from "../../ui/parts";
import { askFields, pickOne } from "../../ui/picker";
import { afterThis, jsonHtml, placeIn } from "../../ui/review";
import { mountZoom } from "../../ui/zoomPan";
import { chooseReading, compareChanged, compareHtml, startCompare, type CompareState } from "./compareView";
import { KIND_WORDS, lineFields, startCorrection, sumHtml, type Corrector } from "./correct";
import { readButtonState, readingModels } from "../../lib/modelChoice";
import { confirmReceipt, deleteReceipt, loadReceipts, readAgain, readAllLocal, readingHealth, readWithModel, reopenReceipt, waitingIds } from "./data";
import { money, receiptDay, receiptName } from "./list";
import { askNewShop, askNotFood, findPayment, loadIngredients, newIngredient, pickIngredient, pickStore, type LineChoice } from "./pickers";

const READING_MS = 3000;

/** What the page shows right of the picture and the JSON. */
type Pane = { kind: "receipt" } | { kind: "line"; line: number; form: Corrector } | { kind: "history" } | { kind: "compare"; s: CompareState };

/** The checks a block of the page already speaks for. */
const SHOWN_CHECKS = new Set(["date", "lines_total"]);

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
  let failure = "";
  let closed = false;
  let release: (() => void) | null = null;
  let unzoom: (() => void) | null = null;
  /** Which local and better models can answer now; null until known. */
  let health: Awaited<ReturnType<typeof readingHealth>> = null;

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

  const render = (): void => {
    if (!receipt) return;
    slot("head").innerHTML = head(receipt);
    renderNotes();
    renderJson();
    const doc = slot("doc");
    const top = doc.scrollTop;
    doc.innerHTML = pane.kind === "history" ? historyHtml() : pane.kind === "compare" ? compareHtml(pane.s) : receiptHtml(receipt);
    doc.scrollTop = top;
  };

  const renderNotes = (): void => {
    const checks = receipt?.confirmedAt ? [] : failedChecks(page?.checks?.filter((c) => !SHOWN_CHECKS.has(c.name)));
    const missing = receipt?.confirmedAt || receipt?.uploadStatus === 4 ? "" : missingSentence(page);
    const reading = readingNote(page?.readState?.state, page?.readState?.requestedModel ?? null);
    slot("notes").innerHTML = [
      failure ? problem(failure) : "",
      offline ? problem(`Only what was read is shown, and nothing can be changed: ${offline}`) : "",
      reading ? notice(`<span>${escapeHtml(reading)}</span>`) : "",
      missing ? notice(`<span>${escapeHtml(missing)}</span>`) : "",
      checks.length ? notice(`<span>${checks.map(escapeHtml).join("<br>")}</span>`) : "",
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
              ? [{ label: "Read", kind: "main", action: "read", disabled: reading, hint: "Send the picture to the model to read the shop, date, lines and total." }]
              : [];
    // Which models can answer is known before the click, from their health.
    const local = readButtonState(health?.local ?? null);
    // Unknown health (the request failed) says nothing either way.
    const better = betterModelOffer(page) ? (health ? readButtonState(health.better) : { usable: true, note: "" }) : null;
    const ok = (page?.readings ?? []).filter((x) => x.outcome === "ok").length;
    const reads: ButtonSpec[] = stored && pane.kind !== "compare"
      ? [
          {
            label: "Read with local models",
            action: "read-local",
            disabled: !can || (health !== null && !local.usable),
            hint: `Each local model (${health?.local.ids.join(", ") || "the pipeline Read receipts"}) reads it in turn, and every answer is kept to compare. The most complete becomes the final, unless you fixed it by hand.${local.note ? ` Now: ${local.note}.` : ""}`,
          },
          ...(better && r.parsed
            ? [
                {
                  label: better.usable ? "Read with better models" : "Better models: none ready",
                  action: "read-better",
                  disabled: !can || !better.usable,
                  hint: `The first of ${health?.better.ids.join(", ") || "the pipeline Read receipts again"} that answers reads it. Its reading becomes the final only if it misses less and you have not fixed anything.${better.note ? ` Now: ${better.note}.` : ""}`,
                },
              ]
            : []),
          {
            label: "Read with…",
            action: "read-with",
            disabled: !can,
            hint: "Choose the one model that reads it, local or better. Its answer is kept to compare, and becomes the final only if it misses less and you have not fixed anything.",
          },
          ...(r.parsed ? [{ label: `Compare readings${ok ? ` · ${ok}` : ""}`, action: "compare", disabled: !can, hint: "The final beside each model's reading: take a value across, type it, or edit it as JSON." }] : []),
        ]
      : [];
    const note = better?.note ? `<small class="rv-model-note" title="${escapeHtml(better.note)}">Better models: ${escapeHtml(better.note)}</small>` : "";
    const rematch = page?.read && can && pane.kind !== "compare" ? button({ label: "Match again", action: "rematch", hint: "Run the rules again for the shop, the payment and the lines. Use after importing a statement or adding ingredients or shops. Nothing you chose is changed." }) : "";
    return `<div class="rv-bar">${path("Receipts", formatAddress({ view: "receipts", item: null }), [receiptName(r), receiptDay(r)].filter(Boolean).join(", "))}<span class="rv-space"></span><small>${escapeHtml(place)}</small>${step("Previous", previous)}${step("Next", next)}</div>
      <div class="rv-bar rv-tools">${note}<span class="rv-space"></span>${reads.map(button).join("")}${rematch}${main.map(button).join("")}</div>`;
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
    const doubt = r.confirmedAt ? null : dateDoubt(reading, r.createdAt, page?.checks);
    const actions: ButtonSpec[] = locked() ? [] : [{ label: "Change", action: "fix-date", hint: "Correct the day the model read. Prices move to it." }];
    const fix = doubt?.fix && !locked() ? button({ label: `Use ${new Date(`${doubt.fix}T12:00:00`).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })}`, kind: "main", action: "fix-date", data: { day: doubt.fix } }) : "";
    return block("Date", value(longDay(reading) || "Not read", doubt?.why ?? (r.corrected ? "with your fixes" : ""), doubt ? "is-bad" : ""), actions, fix, doubt ? "bad" : "");
  };

  // -- Lines --

  /** Lines the user still has to settle: sold, without an ingredient, and not a
   *  product that needs none. */
  const openLines = (): MatchingLine[] =>
    (page?.lines ?? []).filter((l) => l.kind === "product" && !l.matched && !l.product?.ignored && !(l.product?.category && !["food", "drink"].includes(l.product.category)));

  const quantity = (l: Pick<MatchingLine, "quantity" | "unit">): string => (l.quantity === null || l.quantity === 1 ? "" : `${l.quantity}${l.unit ? ` ${l.unit}` : ""}`);

  /** The product the line is, linked, with what it still needs. */
  const productLink = (l: MatchingLine): string => {
    if (!l.product) return "";
    const s = productState({ ...l.product, ingredientName: l.matched?.ingredientName ?? null });
    const words = s.state === "waiting" ? s.words.toLowerCase() : "product";
    return ` <a class="ui-link rv-quiet" href="${escapeHtml(formatAddress({ view: "products", item: l.product.id }))}" title="The product: what this line is at this shop, every receipt it is on">${escapeHtml(words)}</a>`;
  };

  /** What the line is: its ingredient and who said so, or the one step that settles it. */
  const whatItIs = (l: MatchingLine): string => {
    if (l.kind !== "product") return `<span class="rv-quiet">${escapeHtml(KIND_WORDS[l.kind] ?? l.kind)}</span>`;
    if (l.matched) return `<b>${escapeHtml(l.matched.ingredientName)}</b> <small>${escapeHtml(decidedBy(l.matched.source, true).toLowerCase())}</small>`;
    if (l.product?.ignored) return `<span class="rv-quiet">Ignored</span>`;
    if (l.product?.category && !["food", "drink"].includes(l.product.category)) return `<b>Not food</b> <small>${escapeHtml(categoryWords(l.product.category).toLowerCase())}</small>`;
    if (locked()) return `<span class="rv-quiet">None</span>`;
    const best = l.candidates[0];
    const line = String(l.line);
    if (best)
      return `<span class="rv-offer"><span class="ui-state-waiting">${escapeHtml(best.name)}?</span>${button({ label: "Yes", kind: "main", action: "match", data: { line, ingredient: best.id }, hint: best.learned ? "This shop printed it like this before." : "A likely ingredient by name or code. Match the line to it and record its price." })}${button({ label: "Choose…", action: "pick-ingredient", data: { line } })}</span>`;
    return button({ label: "Choose…", action: "pick-ingredient", data: { line }, hint: "Find the ingredient, make a new one, or say it is not food." });
  };

  const lineHtml = (l: MatchingLine): string => {
    if (pane.kind === "line" && pane.line === l.line) return lineEditor(l, pane.form);
    const product = l.kind === "product";
    const open = openLines().includes(l) && !receipt?.confirmedAt;
    return `<tr class="${open ? "rv-left" : ""}${product ? "" : " rv-quiet"}">
        <td><span class="rv-printed">${escapeHtml(l.name)}</span> <span class="rv-quiet">${escapeHtml(quantity(l))}</span>${productLink(l)}</td>
        <td class="rv-what">${whatItIs(l)}</td>
        <td class="ui-number">${escapeHtml(money(l.price, l.currency === readReading(receipt?.parsedJson ?? null)?.currency ? "" : l.currency))}</td>
        <td class="ui-number">${locked() ? "" : button({ label: "Edit", action: "edit-line", data: { line: String(l.line) }, hint: "Fix how this line was read, choose what it is, or remove it." })}</td>
      </tr>`;
  };

  /** The line opened where it stands: what was read, and what it is. */
  const lineEditor = (l: MatchingLine, form: Corrector): string => {
    const i = form.draft.lines.findIndex((x) => x.from === l.line);
    if (i < 0) return "";
    const line = String(l.line);
    const product = l.kind === "product";
    const what = product
      ? `<p>${whatNow(l)}</p><div class="ui-actions">${button({ label: "Choose…", action: "pick-ingredient", data: { line } })}${button({ label: "New ingredient", action: "new-ingredient", data: { line, name: l.name }, hint: "Create it, then match the line to it." })}${l.product ? button({ label: "Not food", action: "not-food", data: { line }, hint: "Household, hygiene or other: no ingredient needed." }) : ""}${l.matched ? button({ label: "No ingredient", action: "unmatch", data: { line }, hint: "Take the ingredient off, drop its price and forget the learned name. For a wrong match." }) : ""}</div>`
      : `<p class="rv-quiet">Not something sold: nothing to match.</p>`;
    return `<tr class="rv-line-open"><td colspan="4">
        <div class="rv-line-halves">
          <div><small>As read</small><div class="rv-edit">${lineFields(form.draft, i)}</div></div>
          <div><small>What it is</small>${what}</div>
        </div>
        <div class="rv-line-foot">${button({ label: "Remove line", kind: "danger", action: "drop-line", hint: "Take the line out of the reading, for something the model made up or read twice. Its price goes too." })}<span class="rv-sum" data-slot="sum" aria-live="polite">${sumHtml(form.draft)}</span><span class="rv-space"></span>${button({ label: "Cancel", action: "cancel" })}${button({ label: "Done", kind: "main", action: "save", hint: "Save how it was read. A matched line keeps its ingredient and its price is recorded again." })}</div>
      </td></tr>`;
  };

  const whatNow = (l: MatchingLine): string => {
    if (l.matched) return `${escapeHtml(l.matched.ingredientName)} <small>${escapeHtml(decidedBy(l.matched.source, true).toLowerCase())}</small>`;
    if (l.product?.category && !["food", "drink"].includes(l.product.category)) return `Not food <small>${escapeHtml(categoryWords(l.product.category).toLowerCase())}</small>`;
    return `<span class="ui-state-waiting">No ingredient yet</span>`;
  };

  const linesHtml = (reading: Reading): string => {
    const lines: MatchingLine[] = page?.read
      ? page.lines
      : reading.items.map((it, line) => ({ line, name: it.name, kind: it.kind, quantity: it.quantity, unit: it.unit, price: it.price, currency: it.currency, matched: null, candidates: [] }));
    if (!lines.length) return block("Lines", value("No lines were read"), [], "", "open");
    const sold = lines.filter((l) => l.kind === "product");
    const open = page ? openLines() : [];
    const settle = open.length && !locked() ? button({ label: `Settle ${open.length} open line${open.length === 1 ? "" : "s"}`, action: "settle", hint: "Go through only the lines that need you, one at a time." }) : "";
    return `<section class="rv-block rv-block-lines"><div class="rv-block-top"><h2>Lines</h2><small>${sold.length - open.length} of ${sold.length} settled</small><span class="rv-space"></span>${settle}</div>
      <table class="rv-lines"><thead><tr><th>Printed</th><th>What it is</th><th class="ui-number">Price</th><th><span class="sr-only">Edit</span></th></tr></thead><tbody>${lines.map(lineHtml).join("")}</tbody></table></section>`;
  };

  // -- Total --

  const totalHtml = (reading: Reading): string => {
    const t = totals(reading);
    const n = reading.items.length;
    if (t.printed === null)
      return block(
        "Total",
        value("No total was read", `The ${n} lines make ${money(t.lines, reading.currency)}. Without a total no payment can be found.`, "is-bad"),
        locked() ? [] : [{ label: `Use ${money(t.lines)}`, kind: "main", action: "fix-total", data: { total: String(t.lines) } }, { label: "Change", action: "fix-total" }],
        "",
        "bad",
      );
    const cell = (label: string, amount: string, cls = ""): string => `<div><small>${escapeHtml(label)}</small><p class="${cls}">${escapeHtml(amount)}</p></div>`;
    const linesLabel = t.discounts ? `${n} lines − discounts ${money(t.discounts)}` : `Sum of the ${n} lines`;
    const diff = t.difference ?? 0;
    const body = `<div class="rv-totals">${cell("Printed", money(t.printed, reading.currency))}${cell(linesLabel, money(t.lines, reading.currency))}${cell(t.agree ? "They match" : "Difference", t.agree ? "✓" : `${diff > 0 ? "+" : "−"}${money(Math.abs(diff))}`, t.agree ? "ui-state-done" : "is-bad")}</div>`;
    const why = t.agree ? "" : diff > 0 ? "The lines make less than the total: a line is probably missing or misread." : "The lines make more than the total: a line may be read twice, or a discount is missing.";
    return block("Total", body, locked() || t.agree ? [] : [{ label: "Change", action: "fix-total", hint: "Correct the total the model read." }], why ? `<small>${escapeHtml(why)}</small>` : "", t.agree ? "" : "bad");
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
      ${attempts.length ? `<section class="rv-block"><h2>Each time it was read</h2><div class="rv-block-body rv-wide"><table class="rv-lines"><tbody>${attempts.join("")}</tbody></table></div></section>` : ""}`;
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
      health = await readingHealth();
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

  const linkTo = (transactionId: string) => send("Linking the payment", "PUT", at("/transaction"), { transactionId, source: "manual" });
  const chooseStore = (storeId: string) => send("Setting the shop", "PUT", at("/store"), { storeId, source: "manual" });
  const matchLine = (line: number, ingredientId: string, extra: object = {}) => send("Matching the line", "PUT", at(`/lines/${line}`), { ingredientId, source: "manual", ...extra });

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

  /** Sets what a line's product is when it is not food; the receipt follows. */
  const notFood = async (line: number): Promise<boolean> => {
    const l = page?.lines.find((x) => x.line === line);
    if (!l?.product) {
      toast("The line has no product yet: choose the shop first.", "err");
      return false;
    }
    const category = await askNotFood(l.product.name);
    if (!category || !(await saveForm())) return false;
    return during("Saving what it is", async () => {
      const res = await api.matchingRequest("PUT", `/products/${encodeURIComponent(l.product!.id)}`, { category });
      if (!res.success) throw new Error(res.error ?? "the server refused");
      await load();
      return true;
    });
  };

  const createIngredient = async (line: number, name: string): Promise<boolean> => {
    const made = await newIngredient(name);
    return !!made && (await saveForm()) && (await matchLine(line, made));
  };

  /** Acts on what the ingredient picker answered; false when nothing was done. */
  const settleWith = async (l: MatchingLine, choice: LineChoice | null): Promise<boolean> => {
    if (!choice) return false;
    if ("id" in choice) return (await saveForm()) && matchLine(l.line, choice.id, choice.packageGrams ? { packageGrams: choice.packageGrams } : {});
    if (choice.other === "n") return createIngredient(l.line, l.name);
    if (choice.other === "f") return notFood(l.line);
    return false;
  };

  const lineChoices = (l: MatchingLine) => [
    { key: "n", label: "New ingredient", hint: "Create it, then match the line to it." },
    ...(l.product ? [{ key: "f", label: "Not food", hint: "Household, hygiene or other: no ingredient needed." }] : []),
  ];

  const chooseIngredient = async (line: number): Promise<void> => {
    const l = page?.lines.find((x) => x.line === line);
    if (l) await settleWith(l, await pickIngredient(l, lineChoices(l)));
  };

  /** Goes through the open lines one at a time, until none is left or the user stops. */
  const settle = async (): Promise<void> => {
    if (!(await mayLeave())) return;
    closeForm();
    render();
    const skipped = new Set<number>();
    const count = openLines().length;
    for (;;) {
      const open = openLines().filter((l) => !skipped.has(l.line));
      if (!open.length || closed) break;
      const l = open[0];
      // Settled ones left the open list; skipped ones are still in it.
      const at = count - open.length + 1;
      const choice = await pickIngredient(l, [...lineChoices(l), { key: "s", label: "Skip", hint: "Leave this one for later." }], `Open line ${at} of ${count}`);
      if (!choice) break;
      if ("other" in choice && choice.other === "s") {
        skipped.add(l.line);
        continue;
      }
      if (!(await settleWith(l, choice))) skipped.add(l.line);
    }
    if (!openLines().length) toast("Every line is settled", "ok");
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
    read: async () => receipt && (await during("Sending it to the model", () => readAgain(receipt!))) && load(),
    "read-local": async () => receipt && (await during("Sending it to the local models", () => readAllLocal([receipt!], false))) && load(),
    "read-better": async () => {
      const sent = await during("Sending it to a better model", async () => {
        const res = await api.readWithBetterModel(id);
        if (!res.success) throw new Error(res.error ?? "the server refused");
        return true;
      });
      if (sent) await load();
    },
    "read-with": async () => {
      if (!receipt) return;
      const h = await readingHealth(true);
      const picks = h ? readingModels(h) : [];
      if (!picks.length) return toast("No model reads pictures: add one to Read receipts in Settings › Models & pipelines", "err");
      const attempts = page?.readings ?? [];
      const picked = await pickOne(
        "Read with which model?",
        "Its answer is kept to compare. It becomes the final only if it misses less and you have not fixed anything.",
        (search) =>
          picks
            .filter((m) => m.id.toLowerCase().includes(search.toLowerCase()))
            .map((m) => {
              const tries = attempts.filter((a) => a.modelId === m.id);
              const ok = tries.filter((a) => a.outcome === "ok").length;
              return {
                id: m.id,
                title: m.id,
                detail: [m.group === "local" ? "Local" : "Better", m.note, tries.length ? `read it ${tries.length}×, ${ok} usable` : ""].filter(Boolean).join(" · "),
                side: page?.readBy?.startsWith(`${m.id} (`) ? "the final" : undefined,
                current: page?.readBy?.startsWith(`${m.id} (`),
              };
            }),
        "No model has that name",
      );
      if (!picked) return;
      if (await during(`Sending it to ${picked.id}`, () => readWithModel(receipt!, picked.id))) await load();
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
      const doubt = dateDoubt(reading, receipt.createdAt, page.checks);
      const printed = new Date(`${(doubt ? doubt.fix : reading.date)?.slice(0, 10)}T12:00:00`).getTime();
      const transaction = await findPayment(page, reading, Number.isNaN(printed) ? receipt.createdAt : printed);
      if (transaction) await linkTo(transaction);
    },
    link: (d) => linkTo(d.transaction!),
    unlink: () => send("Unlinking the payment", "DELETE", at("/transaction")),
    "pick-ingredient": (d) => chooseIngredient(Number(d.line)),
    match: async (d) => (await saveForm()) && matchLine(Number(d.line), d.ingredient!),
    unmatch: async (d) => (await saveForm()) && send("Taking the ingredient off", "DELETE", at(`/lines/${d.line}`)),
    "new-ingredient": (d) => createIngredient(Number(d.line), d.name ?? ""),
    "not-food": (d) => notFood(Number(d.line)),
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
    if (!busy || action === "step") void act[action]?.(target.dataset);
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
  void loadIngredients();
  if (!waitingIds().length) void loadReceipts().then(() => !closed && pane.kind === "receipt" && render()).catch(() => {});
  const clock = window.setInterval(() => {
    if (receipt?.uploadStatus === 4 && !busy) void load();
  }, READING_MS);
  return () => {
    closed = true;
    window.clearInterval(clock);
    release?.();
    unzoom?.();
  };
}
