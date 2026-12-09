import { api, type Receipt, type ReceiptProgress } from "../lib/api";
import { escapeHtml, formatEpoch, setHtml } from "../lib/dom";
import { refreshIcons } from "../lib/icons";
import { checklistDialog, confirmDialog, toast } from "../lib/overlay";
import { beforeConfirming, deletionChoices, folderLeftovers } from "../lib/receiptPage";
import { readingFor, receiptRows } from "../lib/receiptProgress";
import { addressLine, isOldReading, readReading } from "../lib/receiptReading";
import { receiptsAtom } from "../lib/stores";
import { openReceiptEditor } from "./receiptEditor";
import { mountReceiptPage } from "./receiptPage";
import { stagesHtml, tableHtml, type StageFilter } from "./receiptTable";
import { backToDashboard, panelClose, panelOpen, statusBanner } from "./shared";

/** The shared banner, plus the progress and notes an import or a re-read leaves,
 *  which it does not show. */
function importBanner(s: { status: string; message: string }): string {
  const plain = (s.status === "saving" || s.status === "idle") && s.message;
  return plain ? `<div class="banner">${escapeHtml(s.message)}</div>` : statusBanner(s);
}

/** Display status derived from the row; there is no status column in the schema. */
function receiptStatus(r: Receipt): string {
  if (r.confirmedAt) return "confirmed";
  if (r.parsed) return "parsed";
  switch (r.uploadStatus) {
    case 1: return "uploading";
    case 2:
    case 4: return "parsing";
    case 3: return "error";
    default: return "local";
  }
}

/** The OCR payload, or null when unparsed/unparseable. `parsedJson` is a text blob. */
function parsed(r: Receipt): Record<string, unknown> | null {
  if (!r.parsedJson) return null;
  try {
    const v = JSON.parse(r.parsedJson);
    return typeof v === "object" && v !== null ? (v as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

function parsedText(r: Receipt, key: string): string | null {
  const v = parsed(r)?.[key];
  if (v === null || v === undefined) return null;
  return typeof v === "object" ? JSON.stringify(v) : String(v);
}

function detailHtml(r: Receipt): string {
  const status = receiptStatus(r);
  const merchant = parsedText(r, "merchant");
  const total = parsedText(r, "total");
  const currency = parsedText(r, "currency");
  const date = parsedText(r, "date");
  const items = parsed(r)?.items;
  const canConfirm = r.parsed && !r.confirmedAt && r.uploadStatus !== 4;

  return `
    <div class="min-h-0 flex-1 space-y-4 overflow-auto">
      <div class="rounded border border-surface-800 bg-base-100 p-4">
        <h3 class="mb-3 text-sm font-medium text-ink-200">Receipt Info</h3>
        <div class="grid grid-cols-2 gap-3 text-sm">
          <div class="col-span-2"><span class="text-ink-500">ID:</span> <span class="break-all font-mono text-xs text-ink-300">${escapeHtml(r.id)}</span></div>
          <div><span class="text-ink-500">Status:</span> ${status === "parsed" ? `<span class="text-warn-400">` : status === "confirmed" ? `<span class="text-ok-400">` : status === "error" ? `<span class="text-err-400">` : `<span class="text-ink-400">`}${escapeHtml(status)}</span></div>
          <div><span class="text-ink-500">Uploaded:</span> <span class="text-ink-300">${escapeHtml(formatEpoch(r.createdAt))}</span></div>
          ${merchant ? `<div class="col-span-2"><span class="text-ink-500">Merchant:</span> <span class="text-ink-200">${escapeHtml(merchant)}</span></div>` : ""}
          ${total ? `<div><span class="text-ink-500">Total:</span> <span class="font-mono text-ink-200">${escapeHtml(total)}${currency ? ` ${escapeHtml(currency)}` : ""}</span></div>` : ""}
          ${date ? `<div><span class="text-ink-500">Date:</span> <span class="text-ink-200">${escapeHtml(date)}</span></div>` : ""}
          ${Array.isArray(items) ? `<div><span class="text-ink-500">Items:</span> <span class="text-ink-200">${items.length}</span></div>` : ""}
        </div>
        ${r.parseError ? `<div class="mt-3 rounded border border-surface-800 bg-base-100 p-2 text-xs text-err-400">Parse failed: ${escapeHtml(r.parseError)}</div>` : ""}
      </div>

      ${readingHtml(r)}

      <div data-slot="matching"></div>

      <div class="rounded border border-surface-800 bg-base-100 p-4">
        <h3 class="mb-3 text-sm font-medium text-ink-200">Image</h3>
        <img class="max-h-96 w-full rounded object-contain" alt="Receipt ${escapeHtml(r.id)}" data-receipt-image="${escapeHtml(r.id)}" />
        <div class="mt-2 space-y-1 text-xs">
          ${r.archivedPath ? `<div><span class="text-ink-500">Archived:</span> <span class="break-all font-mono text-warn-400">${escapeHtml(r.archivedPath)}</span></div>` : ""}
          ${r.remotePath ? `<div><span class="text-ink-500">Stored:</span> <span class="break-all font-mono text-accent-400">${escapeHtml(r.remotePath)}</span></div>` : ""}
          ${r.localPath ? `<div><span class="text-ink-500">Phone:</span> <span class="break-all font-mono text-ink-400">${escapeHtml(r.localPath)}</span></div>` : ""}
        </div>
      </div>

      ${r.parsedJson ? `<div class="rounded border border-surface-800 bg-base-100 p-4">
        <h3 class="mb-3 text-sm font-medium text-ink-200">Parsed JSON</h3>
        <pre class="max-h-72 overflow-auto whitespace-pre-wrap break-all font-mono text-xs text-ink-300">${escapeHtml(JSON.stringify(parsed(r), null, 2) ?? r.parsedJson)}</pre>
      </div>` : ""}

      <div class="flex flex-wrap items-center gap-3">
        <button class="btn btn-ghost btn-sm" type="button" data-action="receipts-back" title="Back to all receipts">← Back to list</button>
        ${canConfirm ? `<button class="btn btn-primary btn-sm" type="button" data-action="confirm-receipt" data-receipt-id="${escapeHtml(r.id)}" title="You checked this receipt and it is right: lock it, and file its picture in the archive folder. A later statement can still add a missing transaction.">Confirm</button>` : ""}
        ${r.confirmedAt ? `<button class="btn btn-secondary btn-sm" type="button" data-action="reopen-receipt" data-receipt-id="${escapeHtml(r.id)}" title="Unlock this receipt to change it, and put it back in the list to review">Reopen</button>` : ""}
        <button class="btn btn-ghost btn-sm text-err-400" type="button" data-action="delete-receipt" data-receipt-id="${escapeHtml(r.id)}" title="Delete this receipt and its picture. You choose which of its prices, names and stores go too.">Delete…</button>
      </div>
    </div>`;
}

function money(value: number): string {
  return value.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** What the receipt printed about its shop and its sale, with "Read again"
 *  for a reading made by the old reader (or a bad one). */
function readingHtml(r: Receipt): string {
  const reading = readReading(r.parsedJson);
  const id = escapeHtml(r.id);
  const reread = r.confirmedAt ? "" : `<button class="btn btn-secondary btn-xs" type="button" data-action="reparse-receipt" data-receipt-id="${id}" title="Send the picture to the AI model again. A new reading replaces this one and is matched again; if it fails, this one stays.">Read again</button>`;
  if (!reading) {
    return r.remotePath || r.archivedPath
      ? `<div class="rounded border border-surface-800 bg-base-100 p-4"><div class="flex items-center justify-between"><h3 class="text-sm font-medium text-ink-200">Reading</h3>${reread}</div><div class="mt-2 text-sm text-ink-500">Not read yet.</div></div>`
      : "";
  }
  const fact = (label: string, value: string | null | undefined): string =>
    value ? `<div><span class="text-ink-500">${label}:</span> <span class="text-ink-200">${escapeHtml(value)}</span></div>` : "";
  const amount = (n: number | null): string | null => (n === null ? null : `${money(n)} ${reading.currency ?? ""}`);
  const taxId = reading.taxId ? `${reading.taxIdKind ? `${reading.taxIdKind.toUpperCase()} ` : ""}${reading.taxId}` : null;
  const payment = reading.paymentMethod
    ? `${reading.paymentMethod}${reading.cardLast4 ? ` ····${reading.cardLast4}` : ""}`
    : reading.cardLast4
      ? `card ····${reading.cardLast4}`
      : null;
  return `
    <div class="rounded border border-surface-800 bg-base-100 p-4">
      <div class="mb-3 flex items-center justify-between">
        <h3 class="text-sm font-medium text-ink-200">Reading</h3>
        <div class="flex items-center gap-2">
          ${isOldReading(reading) ? `<span class="text-xs text-warn-400">read by the old reader</span>` : ""}
          ${r.corrected ? `<span class="text-xs text-ok-400">corrected by you</span>` : ""}
          ${r.confirmedAt || r.uploadStatus === 4 ? "" : `<button class="btn btn-secondary btn-xs" type="button" data-action="correct-receipt" data-receipt-id="${id}" title="Fix what was read wrong: the shop, the date, the total or the lines. The picture is shown beside the form.">Correct…</button>`}
          ${reread}
        </div>
      </div>
      <div class="grid grid-cols-2 gap-x-4 gap-y-1 text-sm">
        ${fact("Brand", reading.brand)}
        ${fact("Issued by", reading.merchant)}
        ${fact("Tax id", taxId)}
        ${fact("VAT number", reading.vatNumber)}
        ${fact("Address", addressLine(reading) || null)}
        ${fact("Branch", reading.branch)}
        ${fact("Website", reading.website)}
        ${fact("Receipt no.", reading.receiptNumber)}
        ${fact("Paid by", payment)}
        ${fact("Loyalty", reading.loyalty)}
        ${fact("Subtotal", amount(reading.subtotal))}
        ${fact("Total", amount(reading.total))}
      </div>
      ${reading.vat.length ? `<div class="mt-2 text-xs text-ink-500">VAT: ${reading.vat.map((v) => `${v.rate}% ${money(v.amount)}${v.base !== null ? ` on ${money(v.base)}` : ""}`).map(escapeHtml).join(" · ")}</div>` : ""}
      ${reading.discounts.length ? `<div class="mt-1 text-xs text-ink-500">Discounts: ${reading.discounts.map((d) => `${d.description} −${money(d.amount)}`).map(escapeHtml).join(" · ")}</div>` : ""}
    </div>`;
}

/** How often the list looks for changes: often while a receipt is being read,
 *  otherwise only for what a phone may have sent. */
const BUSY_MS = 3000;
const QUIET_MS = 15_000;

/** Receipts — every receipt and how far it got, detail pane with lazily loaded image.
 *  The header carries the import form: pick one or many receipt pictures,
 *  they upload to the server's OCR endpoint and are read and matched there. */
export function mount(root: HTMLElement): () => void {
  let pageEl: HTMLElement | null = null;
  let pageFor: string | null = null;
  let filter: StageFilter = "all";
  let page = 1;
  // What only the server knows; null when it does not answer.
  let progress: ReceiptProgress | null = null;
  let progressAt = 0;
  let stopped = false;
  root.innerHTML = `
    <div data-slot="content"></div>
    <input type="file" accept="image/*" multiple hidden data-import-input />
  `;
  const content = root.querySelector("[data-slot='content']") as HTMLElement;
  const importInput = root.querySelector<HTMLInputElement>("[data-import-input]") as HTMLInputElement;

  const render = (): void => {
    const s = receiptsAtom.get();
    // The list fills the window and scrolls only its rows, so the filters and the
    // page numbers stay in sight; a receipt scrolls with the page.
    content.className = s.selectedId ? "" : "flex min-h-0 flex-1 flex-col";
    if (s.selectedId) {
      const r = s.items.find((x) => x.id === s.selectedId);
      setHtml(
        content,
        `
        ${panelOpen("Receipt Details", r ? `ID: ${r.id}` : "", "panel-fit")}
          ${importBanner(s)}
          ${r ? detailHtml(r) : `<div class="flex h-full items-center justify-center text-sm text-ink-500">Receipt not found</div>`}
        ${panelClose}`,
      );
      // The matching page keeps its state (AI proposals, what is folded) while
      // the same receipt stays open, so a refresh re-attaches it.
      const slot = content.querySelector<HTMLElement>("[data-slot='matching']");
      if (slot && r) {
        if (pageFor === r.id && pageEl) {
          slot.replaceWith(pageEl);
        } else {
          pageEl = slot;
          pageFor = r.id;
          mountReceiptPage(slot, r.id, () => void list());
        }
      }
      void loadImages();
    } else {
      const rows = receiptRows(s.items, progress);
      const imports = `<div class="flex flex-wrap gap-2">
          <button class="btn btn-secondary btn-sm" type="button" data-action="import-receipts" title="Choose one or more pictures to send to the server, which reads and matches each one">
            <i data-lucide="image-plus" class="h-4 w-4"></i>
            Import receipts
          </button>
          <button class="btn btn-secondary btn-sm" type="button" data-action="import-receipt-folder" title="Send every picture in a folder and its subfolders. Skips the ones already imported, and asks before sending.">
            <i data-lucide="folder-plus" class="h-4 w-4"></i>
            Import folder
          </button>
        </div>`;
      // The list refreshes by itself: keep the place and the focused button.
      const top = content.querySelector("[data-receipt-scroll]")?.scrollTop ?? 0;
      const focused = content.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset : null;
      const focusKey = focused?.action ? { ...focused } : null;
      setHtml(
        content,
        `
        ${panelOpen("Receipts", "Track and manage your expenses", "panel-fit")}
          ${importBanner(s)}
          ${stagesHtml(rows, filter, imports)}
          ${tableHtml(rows, filter, page, progressAt)}
          <div>${backToDashboard()}</div>
        ${panelClose}`,
      );
      const scroller = content.querySelector("[data-receipt-scroll]");
      if (scroller) scroller.scrollTop = top;
      if (focusKey) {
        Array.from(content.querySelectorAll<HTMLElement>(`[data-action="${focusKey.action}"]`))
          .find((b) => b.dataset.receiptId === focusKey.receiptId && b.dataset.stage === focusKey.stage && b.dataset.page === focusKey.page)
          ?.focus({ preventScroll: true });
      }
    }
    refreshIcons(content);
  };

  /** Fills in any `<img data-receipt-image>` placeholder with bytes from disk. */
  const loadImages = async (): Promise<void> => {
    const placeholders = Array.from(root.querySelectorAll<HTMLImageElement>("img[data-receipt-image]"));
    await Promise.all(
      placeholders.map(async (img) => {
        const id = img.dataset.receiptImage;
        if (!id || img.dataset.receiptLoaded === "1") return;
        try {
          const res = await api.readReceiptPicture(id);
          if (res.success && res.data) {
            img.src = `data:${res.data.contentType};base64,${res.data.base64}`;
            img.dataset.receiptLoaded = "1";
          } else {
            img.replaceWith(
              Object.assign(document.createElement("div"), {
                className: "p-4 text-center text-xs text-ink-500",
                textContent: res.error ?? "Image unavailable",
              }),
            );
          }
        } catch (e) {
          img.replaceWith(
            Object.assign(document.createElement("div"), {
              className: "p-4 text-center text-xs text-ink-500",
              textContent: `Image unavailable: ${e}`,
            }),
          );
        }
      }),
    );
  };

  const loadProgress = async (): Promise<void> => {
    const res = await api.receiptProgress().catch(() => null);
    progress = res?.success ? (res.data ?? null) : null;
    progressAt = Date.now();
  };

  /** Looks for changes without a banner, and draws only when there are some. */
  const refresh = async (): Promise<void> => {
    const before = receiptsAtom.get().items;
    const key = (items: Receipt[]): string =>
      JSON.stringify([items, progress?.reading.map((r) => r.id), progress?.waiting, progress?.review]);
    const drawn = key(before);
    const [res] = await Promise.all([api.listReceipts().catch(() => null), loadProgress()]);
    if (stopped) return;
    const s = receiptsAtom.get();
    // Something else loaded the list meanwhile: that one is newer.
    const items = res?.success && res.data && s.items === before ? res.data : s.items;
    if (s.selectedId) return;
    if (key(items) === drawn) return;
    receiptsAtom.set({ ...s, items });
  };

  const list = async (): Promise<void> => {
    receiptsAtom.set({ ...receiptsAtom.get(), status: "loading", message: "" });
    try {
      // The rows are local: they do not wait for the server.
      void loadProgress().then(() => {
        if (!stopped && !receiptsAtom.get().selectedId) render();
      });
      const res = await api.listReceipts();
      if (res.success && res.data) {
        const s = receiptsAtom.get();
        const stillExists = s.selectedId ? res.data.find((r) => r.id === s.selectedId) : null;
        receiptsAtom.set({ items: res.data, selectedId: stillExists ? s.selectedId : null, status: "idle", message: "" });
      } else {
        receiptsAtom.set({ ...receiptsAtom.get(), status: "error", message: res.error ?? "Failed to load receipts" });
      }
    } catch (e) {
      receiptsAtom.set({ ...receiptsAtom.get(), status: "error", message: `Failed to load receipts: ${e}` });
    }
  };

  const select = async (id: string): Promise<void> => {
    receiptsAtom.set({ ...receiptsAtom.get(), status: "loading", message: "" });
    try {
      const res = await api.readReceipt(id);
      if (res.success && res.data) {
        receiptsAtom.set({ ...receiptsAtom.get(), selectedId: res.data.id, status: "idle", message: "" });
      } else {
        receiptsAtom.set({ ...receiptsAtom.get(), status: "error", message: res.error ?? "Failed to read receipt" });
      }
    } catch (e) {
      receiptsAtom.set({ ...receiptsAtom.get(), status: "error", message: `Failed to read receipt: ${e}` });
    }
  };

  const fail = (message: string): void => receiptsAtom.set({ ...receiptsAtom.get(), status: "error", message });

  /** Confirms a receipt and goes back to the ones left to review. Asks first
   *  only when a check failed or something is still open. */
  const confirm = async (id: string): Promise<void> => {
    try {
      const page = await api.getReceiptMatching(id);
      if (!page.success || !page.data) return fail(page.error ?? "Could not check the receipt");
      const open = beforeConfirming(page.data);
      if (open.length) {
        const ok = await confirmDialog(
          "Confirm anyway?",
          `Still open: ${open.join(" · ")}. Confirming locks the receipt as it is.${page.data.transactionId ? "" : " A later statement can still add its transaction."}`,
          "Confirm",
          "btn-primary",
        );
        if (!ok) return;
      }
      const res = await api.confirmReceipt(id);
      if (!res.success) return fail(res.error ?? "Could not confirm the receipt");
      pageFor = null;
      receiptsAtom.set({ ...receiptsAtom.get(), selectedId: null });
      await list();
      toast("Receipt confirmed", "ok");
    } catch (e) {
      fail(`Could not confirm the receipt: ${e}`);
    }
  };

  /** Unlocks a receipt, which stays open so it can be changed. */
  const reopen = async (id: string): Promise<void> => {
    try {
      const res = await api.reopenReceipt(id);
      if (!res.success) return fail(res.error ?? "Could not reopen the receipt");
      // The matching page was drawn locked; have it loaded again.
      pageFor = null;
      await list();
    } catch (e) {
      fail(`Could not reopen the receipt: ${e}`);
    }
  };

  /** Deletes a receipt, after asking which of its changes go with it. */
  const remove = async (id: string): Promise<void> => {
    try {
      const page = await api.getReceiptMatching(id);
      if (!page.success || !page.data) return fail(page.error ?? "Could not load what this receipt did");
      const choices = deletionChoices(page.data.effects);
      const undo = await checklistDialog(
        "Delete this receipt?",
        [
          "The receipt and its picture are deleted for good.",
          page.data.transactionId ? "Its transaction stays, without a receipt." : "",
          choices.length ? "Tick what else to undo:" : "",
        ]
          .filter(Boolean)
          .join(" "),
        choices,
      );
      if (!undo) return;
      const res = await api.deleteReceipt(id, undo);
      if (!res.success) return fail(res.error ?? "Could not delete the receipt");
      receiptsAtom.set({ ...receiptsAtom.get(), selectedId: null });
      await list();
      if (res.data?.pictureRemoved === false) toast("Receipt deleted, but its picture could not be removed", "err");
      else toast("Receipt deleted", "ok");
    } catch (e) {
      fail(`Could not delete the receipt: ${e}`);
    }
  };

  // On the view's own element: the router reuses `root`, so a listener there would
  // outlive the view and import a folder once per past visit.
  content.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-receipt-id]");
    if (row?.dataset.receiptId && !target.closest("[data-action]")) {
      void select(row.dataset.receiptId);
      return;
    }
    if (target.closest("[data-action='receipts-back']")) {
      receiptsAtom.set({ ...receiptsAtom.get(), selectedId: null });
      return;
    }
    if (target.closest("[data-action='import-receipts']")) {
      importInput.value = "";
      importInput.click();
      return;
    }
    if (target.closest("[data-action='import-receipt-folder']")) {
      void importFolder();
      return;
    }
    const openBtn = target.closest<HTMLElement>("[data-action='open-receipt']");
    if (openBtn?.dataset.receiptId) {
      void select(openBtn.dataset.receiptId);
      return;
    }
    const turnTo = (to: number): void => {
      page = to;
      render();
      content.querySelector("[data-receipt-scroll]")?.scrollTo({ top: 0 });
    };
    const filterBtn = target.closest<HTMLElement>("[data-action='filter-receipts']");
    if (filterBtn) {
      filter = filterBtn.dataset.stage as StageFilter;
      turnTo(1);
      return;
    }
    const pageBtn = target.closest<HTMLElement>("[data-action='receipts-page']");
    if (pageBtn) {
      turnTo(Number(pageBtn.dataset.page));
      return;
    }
    const confirmBtn = target.closest<HTMLElement>("[data-action='confirm-receipt']");
    if (confirmBtn?.dataset.receiptId) void confirm(confirmBtn.dataset.receiptId);
    const reopenBtn = target.closest<HTMLElement>("[data-action='reopen-receipt']");
    if (reopenBtn?.dataset.receiptId) void reopen(reopenBtn.dataset.receiptId);
    const deleteBtn = target.closest<HTMLElement>("[data-action='delete-receipt']");
    if (deleteBtn?.dataset.receiptId) void remove(deleteBtn.dataset.receiptId);
    const correctBtn = target.closest<HTMLElement>("[data-action='correct-receipt']");
    if (correctBtn?.dataset.receiptId) {
      const receipt = receiptsAtom.get().items.find((x) => x.id === correctBtn.dataset.receiptId);
      if (receipt)
        openReceiptEditor(receipt, () => {
          // The matching page shows the old reading's lines; have it loaded again.
          pageFor = null;
          void list().then(() => toast("Correction saved", "ok"));
        });
      return;
    }
    const reparseBtn = target.closest<HTMLElement>("[data-action='reparse-receipt']");
    if (reparseBtn?.dataset.receiptId) {
      void reparse(reparseBtn.dataset.receiptId);
      return;
    }
  });
  importInput.addEventListener("change", () => {
    void importFiles(Array.from(importInput.files ?? []));
  });

  /** Asks the server to read the receipt again, then watches the row until
   *  the new reading (or its error) lands, as the import does. */
  const reparse = async (id: string): Promise<void> => {
    if (receiptsAtom.get().items.find((x) => x.id === id)?.corrected) {
      const ok = await confirmDialog("Read again?", "A new reading replaces your corrections.", "Read again");
      if (!ok) return;
    }
    const before = receiptsAtom.get().items.find((x) => x.id === id)?.updatedAt ?? 0;
    receiptsAtom.set({ ...receiptsAtom.get(), status: "saving", message: "Reading the receipt again..." });
    try {
      const res = await api.reparseReceipt(id);
      if (!res.success) {
        receiptsAtom.set({ ...receiptsAtom.get(), status: "error", message: res.error ?? "Could not read the receipt again" });
        return;
      }
    } catch (e) {
      receiptsAtom.set({ ...receiptsAtom.get(), status: "error", message: `Could not read the receipt again: ${e}` });
      return;
    }
    const deadline = Date.now() + 120_000;
    while (Date.now() < deadline) {
      await new Promise((r) => setTimeout(r, 3000));
      const res = await api.listReceipts().catch(() => null);
      const row = res?.success ? res.data?.find((x) => x.id === id) : undefined;
      // upload_status 4 is "parsing"; the job always leaves it, parsed or failed.
      if (row && row.uploadStatus !== 4 && row.updatedAt > before) {
        await list();
        receiptsAtom.set({
          ...receiptsAtom.get(),
          status: row.parseError ? "error" : "saved",
          message: row.parseError ? `Reading failed: ${row.parseError}` : "Read again",
        });
        return;
      }
    }
    await list();
    receiptsAtom.set({ ...receiptsAtom.get(), status: "idle", message: "Still reading; refresh later" });
  };

  void list();
  const unsub = receiptsAtom.subscribe(render);

  let refreshing = false;
  let lastRefresh = Date.now();
  const clock = setInterval(() => {
    for (const cell of content.querySelectorAll<HTMLElement>("[data-reading-since]")) {
      cell.textContent = readingFor(Date.now() - Number(cell.dataset.readingSince));
    }
    const s = receiptsAtom.get();
    const every = s.items.some((r) => r.uploadStatus === 4) ? BUSY_MS : QUIET_MS;
    if (refreshing || s.selectedId || s.status === "loading" || Date.now() - lastRefresh < every) return;
    refreshing = true;
    void refresh().finally(() => {
      refreshing = false;
      lastRefresh = Date.now();
    });
  }, 1000);
  return () => {
    stopped = true;
    clearInterval(clock);
    unsub();
  };
}

/** Upload → OCR poll, narrated on the view's banner. Nothing is booked:
 *
 *  One pick can carry many pictures; each is its own HTTP request (the OCR
 *  endpoint takes a single file part), so results are counted per receipt.
 *  The rows land in the shared database the moment the server accepts an
 *  upload, so the list refreshes live while parsing — the poll just watches
 *  for each receipt to reach a terminal parse state (like the phone does
 *  against `/:id/parse`); the server matches each receipt once it is read. */
const importFiles = async (picked: File[]): Promise<void> => {
  if (picked.length === 0) return;
  receiptsAtom.set({
    ...receiptsAtom.get(),
    status: "saving",
    message: `Uploading ${plural(picked.length)}...`,
  });

  const drops = await Promise.all(
    picked.map(async (f) => ({
      name: f.name,
      data: await readReceiptFileAsDataURL(f),
    })),
  );
  const uploaded = await api.uploadReceiptFiles(drops);
  if (!uploaded.success || !uploaded.data) {
    receiptsAtom.set({
      ...receiptsAtom.get(),
      status: "error",
      message: uploaded.error ?? "Receipt upload failed",
    });
    return;
  }
  await followImport(uploaded.data);
};

/** Picks a folder, says what would be sent, and sends it once confirmed: one
 *  request per picture, so the banner can count them. */
const importFolder = async (): Promise<void> => {
  const banner = (status: "idle" | "saving" | "error", message: string): void =>
    receiptsAtom.set({ ...receiptsAtom.get(), status, message });
  try {
    const res = await api.scanReceiptFolder();
    if (!res.success) return banner("error", res.error ?? "Could not read the folder");
    const scan = res.data;
    if (!scan) return;
    const left = folderLeftovers(scan);
    if (scan.files.length === 0) {
      return banner("idle", [`Nothing to send from ${scan.folder}`, ...left].join(" · "));
    }
    const ok = await confirmDialog(
      `Send ${plural(scan.files.length)}?`,
      [`From ${scan.folder}, subfolders included.`, ...left.map((l) => `${l}.`)].join(" "),
      "Send",
      "btn-primary",
    );
    if (!ok) return;
    const results: UploadResult[] = [];
    for (const [i, path] of scan.files.entries()) {
      banner("saving", `Uploading ${i + 1} of ${plural(scan.files.length)}...`);
      const sent = await api.uploadReceiptPath(path).catch((e) => ({ success: false, data: null, error: String(e) }));
      results.push({
        name: path.split("/").pop() ?? path,
        id: sent.success ? (sent.data ?? null) : null,
        error: sent.error ?? null,
      });
    }
    await followImport(results);
  } catch (e) {
    banner("error", `Could not import the folder: ${e}`);
  }
};

interface UploadResult {
  name: string;
  id: string | null;
  error: string | null;
}

function plural(n: number): string {
  return `${n} receipt${n !== 1 ? "s" : ""}`;
}

/** How long to wait without any receipt finishing before giving up watching.
 *  The server reads a few at a time, and one read can wait out a rate limit
 *  and try several models. */
const STALLED_MS = 300_000;

/** Watches uploaded receipts until each is read, then sums up the import. */
const followImport = async (uploads: UploadResult[]): Promise<void> => {
  const imported = uploads.filter((r) => r.id);
  const uploadFailed = uploads.filter((r) => !r.id).map((r) => `${r.name}: ${r.error}`);
  if (imported.length === 0) {
    receiptsAtom.set({
      ...receiptsAtom.get(),
      status: "error",
      message: `No receipt was imported — ${uploadFailed.join("; ")}`,
    });
    return;
  }
  const ids = imported.map((r) => r.id as string);

  // Refreshes the list without touching the banner (poll loop does the talking).
  const refreshQuiet = async (message: string): Promise<boolean> => {
    try {
      const res = await api.listReceipts();
      if (res.success && res.data) {
        const current = receiptsAtom.get();
        const selected = current.selectedId
          ? res.data.find((r) => r.id === current.selectedId) ?? null
          : null;
        // Leave the view alone when nothing moved: a folder is watched for minutes.
        if (current.message === message && JSON.stringify(current.items) === JSON.stringify(res.data)) return true;
        receiptsAtom.set({
          items: res.data,
          selectedId: selected?.id ?? null,
          status: "saving",
          message,
        });
        return true;
      }
    } catch {
      // A poll failure must not kill the import; the next tick retries.
    }
    return false;
  };

  let deadline = Date.now() + STALLED_MS;
  const unresolved = new Set(ids);
  /** Upload responses already account for every receipt; parse result is
   *  tracked here: the final `parseError`, null when it was
   *  read. One still in `unresolved` at the end ran out of time. */
  const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
  const parseOutcome = new Map<string, string | null>();
  while (Date.now() < deadline && unresolved.size > 0) {
    await sleep(3000);
    const message = `Parsing ${plural(unresolved.size)}...`;
    await refreshQuiet(message);
    const rows = receiptsAtom.get().items;
    for (const id of [...unresolved]) {
      const row = rows.find((r) => r.id === id);
      if (!row) continue;
      if (row.parsed || row.parseError) {
        parseOutcome.set(id, row.parseError);
        unresolved.delete(id);
        deadline = Date.now() + STALLED_MS;
      }
    }
  }
  // Nothing is booked from a receipt: the server has matched each one that
  // parsed (store, transaction, lines) and its page shows what it did.
  await refreshQuiet("");
  const parseFailed = [...parseOutcome.entries()]
    .filter(([, err]) => err !== null)
    .map(([id, err]) => `${idShort(id)}: ${err}`);
  const notes = [
    ...(parseFailed.length ? [`${plural(parseFailed.length)} did not parse (${parseFailed.join("; ")})`] : []),
    ...(unresolved.size > 0 ? [`${plural(unresolved.size)} still parsing`] : []),
    ...(uploadFailed.length ? [`uploads failed: ${uploadFailed.join("; ")}`] : []),
  ];
  receiptsAtom.set({
    ...receiptsAtom.get(),
    status: notes.length ? "idle" : "saved",
    message: notes.length ? [`Sent ${plural(ids.length)}`, ...notes].join(" · ") : `Imported ${plural(ids.length)}; each one is matched on its page`,
  });
};

/** Short label for a receipt id in the summary line. */
function idShort(id: string): string {
  return id.slice(0, 8);
}

/** Reads a picked file as its data URL; the upload command strips the
 *  base64 wrapper. */
function readReceiptFileAsDataURL(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error(`could not read ${file.name}`));
    reader.readAsDataURL(file);
  });
}

