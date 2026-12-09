import { api, isEnvelopeFailure, type FinanceAccountRoot, type ImportPreview, type StatementDetail, type StatementFeedStatus, type StatementImportBatchEntry, type StatementImportLine, type StatementSummary } from "../../lib/api";
import { setHtml } from "../../lib/dom";
import { refreshIcons } from "../../lib/icons";
import { isImportable, selectableLineIds } from "../../lib/statementReview";
import { statementsAtom } from "../../lib/stores";
import { backToDashboard, panelClose, panelOpen, statusBanner } from "../shared";
import { basename } from "./format";
import { AWAITING_STATUSES, groupStatements, listHtml, feedCard } from "./list";
import { detailHtml } from "./statementReview";
import { fileHtml } from "./fileReview";

/** Statements — staged bank/broker files, review, import, feeds. */
export function mount(root: HTMLElement): () => void {
  root.innerHTML = `<div data-slot="content"></div>`;
  const content = root.querySelector("[data-slot='content']") as HTMLElement;
  let feeds: StatementFeedStatus[] = [];
  /** Existing accounts for the transfer counterpart picker; `listAccounts`
   *  is the desktop's local read, so it is cheap and always current. */
  let accounts: { id: string; name: string; type: string }[] = [];
  /** The institutions an import can go under. The user picks one of these,
   *  never an account: the server picks the account inside it. */
  let roots: FinanceAccountRoot[] = [];

  const loadAccounts = async (): Promise<void> => {
    try {
      const [res, rootsRes] = await Promise.all([api.listAccounts(), api.listAccountRoots()]);
      if (!isEnvelopeFailure(rootsRes)) {
        roots = ((rootsRes as { data?: unknown }).data ?? []) as FinanceAccountRoot[];
      }
      if (isEnvelopeFailure(res)) return;
      accounts = ((res as { data?: unknown }).data ?? []) as { id: string; name: string; type: string }[];
      // A late list must not silently keep showing a stale or empty picker.
      render();
    } catch {
      // The picker degrades to "import as expense/income".
    }
  };

  const selectedSet = (): Set<string> => new Set(statementsAtom.get().selectedLines);

  /** Files picked in the drop form, kept here rather than in the atom: they
   *  are transient UI state and re-renders must not lose them. */
  let pickedFiles: File[] = [];

  /** Reads one picked file as base64, stripping the data-URL prefix. */
  const readAsBase64 = (file: File): Promise<string> =>
    new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const result = String(reader.result ?? "");
        const comma = result.indexOf(",");
        resolve(comma >= 0 ? result.slice(comma + 1) : result);
      };
      reader.onerror = () => reject(new Error(`could not read ${file.name}`));
      reader.readAsDataURL(file);
    });

  /** Re-applies the drop form's transient state after a re-render, since
   *  `setHtml` rebuilds it from markup that knows nothing about the picks. */
  const syncDropForm = (): void => {
    const details = content.querySelector<HTMLDetailsElement>("details[data-slot='drop-form']");
    const label = content.querySelector<HTMLElement>("[data-drop-selected]");
    const add = content.querySelector<HTMLButtonElement>("[data-action='drop-statement-files']");
    if (!label || !add) return;
    if (pickedFiles.length === 0) {
      label.textContent = "No files chosen";
      add.disabled = true;
      return;
    }
    label.textContent =
      pickedFiles.length === 1 ? pickedFiles[0].name : `${pickedFiles.length} files chosen`;
    add.disabled = false;
    if (details) details.open = true;
  };

  const dropStatementFiles = async (): Promise<void> => {
    const source = content.querySelector<HTMLSelectElement>("[data-drop-source]")?.value ?? "";
    const files = pickedFiles;
    if (files.length === 0 || !source) return;
    statementsAtom.set({ ...statementsAtom.get(), status: "saving", message: "" });
    rerender();
    try {
      const drops = await Promise.all(
        files.map(async (file) => ({ name: file.name, data: await readAsBase64(file) })),
      );
      const res = await api.addStatementFiles(source, drops);
      if (!res.success) throw new Error(res.error ?? "Could not place the files");
      const placed = res.data ?? [];
      // The dropdown's live value wins over the atom: the render that opened
      // the form may be older than a change the user just made.
      localStorage.setItem("maia.statements.lastDropSource", source);
      const dir = placed[0]?.replace(/[/\\][^/\\]*$/, "") ?? "the dump folder";
      pickedFiles = [];
      statementsAtom.set({
        ...statementsAtom.get(),
        lastDropSource: source,
        status: "saved",
        message: `${placed.length} file(s) placed in ${dir}. The watcher stages them automatically.`,
      });
      rerender();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Adding statements failed: ${e}`,
      });
      rerender();
    }
  };

  /** Per-line type/category/counterpart edits, kept here rather than only in
   *  the DOM.
   *
   *  Every selection change rebuilds the page from the atom, and now a landing
   *  preview can rebuild it again a moment later — so a category typed into a
   *  row has to survive a re-render that happens while it is being typed. The
   *  same reason `pickedFiles` and `syncDropForm` exist. */
  const lineEdits: Record<string, { type?: string; category?: string; counterpart?: string }> = {};

  /** Re-applies those edits, plus focus and caret, after a rebuild. */
  const syncLineEdits = (): void => {
    const field = (attribute: string, id: string) =>
      content.querySelector<HTMLInputElement | HTMLSelectElement>(
        `[${attribute}="${CSS.escape(id)}"]`,
      );
    for (const [id, edit] of Object.entries(lineEdits)) {
      const type = field("data-type-for", id);
      if (type && edit.type !== undefined) type.value = edit.type;
      const category = field("data-category-for", id);
      if (category && edit.category !== undefined) category.value = edit.category;
      const counterpart = field("data-counterpart-for", id);
      if (counterpart && edit.counterpart !== undefined) counterpart.value = edit.counterpart;
    }
  };

  /** What the user is typing into, so a rebuild does not take the cursor. */
  const focusMark = (): { selector: string; start: number | null } | null => {
    const active = document.activeElement as HTMLInputElement | HTMLSelectElement | null;
    if (!active || !content.contains(active)) return null;
    for (const attribute of ["data-category-for", "data-type-for", "data-counterpart-for"]) {
      const value = active.getAttribute(attribute);
      if (value) {
        return {
          selector: `[${attribute}="${CSS.escape(value)}"]`,
          start: active instanceof HTMLInputElement ? active.selectionStart : null,
        };
      }
    }
    return null;
  };

  const render = (): void => {
    const focused = focusMark();
    const state = statementsAtom.get();
    const accountOptions = accounts.map((a) => ({ id: a.id, name: a.name, type: a.type }));
    if (state.selectedId && state.detail) {
      setHtml(
        content,
        `${panelOpen("Statement Review", state.detail.statement.institution, "panel-fit")}
          ${statusBanner(state)}
          ${detailHtml(state.detail as StatementDetail, selectedSet(), accountOptions)}
        ${panelClose}`,
      );
    } else if (state.fileReview) {
      setHtml(
        content,
        `${panelOpen("File review", basename(state.fileReview.path), "panel-fit")}
          ${statusBanner(state)}
          ${fileHtml(
            state.fileReview.statements as StatementDetail[],
            selectedSet(),
            accountOptions,
            state.preview as ImportPreview | null,
            state.previewing,
            state.rootChoices,
            roots,
          )}
        ${panelClose}`,
      );
    } else {
      setHtml(
        content,
        `${panelOpen("Statements", "Review staged bank and broker statements before importing", "panel-fit")}
          ${statusBanner(state)}
          ${feedCard(feeds)}
          <div class="flex flex-wrap items-center gap-2">
            <select class="select select-sm select-bordered" data-filter="status">
              <option value="awaiting" ${state.filter === "awaiting" ? "selected" : ""}>Awaiting approval</option>
              <option value="" ${state.filter === "" ? "selected" : ""}>All statuses</option>
              <option value="staged" ${state.filter === "staged" ? "selected" : ""}>Staged</option>
              <option value="partial" ${state.filter === "partial" ? "selected" : ""}>Partially imported</option>
              <option value="imported" ${state.filter === "imported" ? "selected" : ""}>Imported</option>
              <option value="ignored" ${state.filter === "ignored" ? "selected" : ""}>Ignored</option>
              <option value="error" ${state.filter === "error" ? "selected" : ""}>Parse errors</option>
            </select>
            <select class="select select-sm select-bordered" data-filter="source">
              <option value="">All sources</option>
              <option value="credit_agricole" ${state.source === "credit_agricole" ? "selected" : ""}>Crédit Agricole</option>
              <option value="trading212" ${state.source === "trading212" ? "selected" : ""}>Trading 212</option>
              <option value="firstrade" ${state.source === "firstrade" ? "selected" : ""}>Firstrade</option>
            </select>
            <button class="btn btn-ghost btn-sm" type="button" data-action="scan">Scan dump folders</button>
            <button class="btn btn-ghost btn-sm" type="button" data-action="refresh">Refresh</button>
          </div>
          <details class="rounded-lg border border-base-300 bg-base-200/40" data-slot="drop-form">
            <summary class="cursor-pointer px-3 py-2 text-sm font-medium text-ink-200 select-none">Add statement…</summary>
            <div class="flex flex-wrap items-center gap-2 border-t border-base-300 px-3 py-2">
              <select class="select select-sm select-bordered" data-drop-source>
                <option value="credit_agricole"${state.lastDropSource === "credit_agricole" ? " selected" : ""}>Crédit Agricole</option>
                <option value="trading212"${state.lastDropSource === "trading212" ? " selected" : ""}>Trading 212</option>
                <option value="firstrade"${state.lastDropSource === "firstrade" ? " selected" : ""}>Firstrade</option>
              </select>
              <input type="file" class="hidden" data-drop-input accept=".csv,.txt" multiple />
              <button class="btn btn-ghost btn-sm" type="button" data-action="choose-statement-files">Choose files…</button>
              <span class="text-sm text-ink-500" data-drop-selected>No files chosen</span>
              <button class="btn btn-primary btn-sm" type="button" data-action="drop-statement-files" disabled>Add</button>
            </div>
          </details>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="text-sm text-ink-400">${state.items.length} statement${state.items.length !== 1 ? "s" : ""}</div>
            <button class="btn btn-ghost btn-xs" type="button" data-action="select-all-statements" ${(state.items as StatementSummary[]).some((s) => s.pendingCount > 0 || s.errorCount > 0) ? "" : "disabled"}>Select all to import</button>
          </div>
          ${listHtml(state.items as StatementSummary[], state.selectedId, state.selectedStatements)}
          <div>${backToDashboard()}</div>
        ${panelClose}`,
      );
    }
    content.querySelectorAll<HTMLInputElement>("[data-indeterminate]").forEach((el) => {
      el.indeterminate = true;
    });
    syncLineEdits();
    if (focused) {
      const el = content.querySelector<HTMLInputElement | HTMLSelectElement>(focused.selector);
      el?.focus();
      if (el instanceof HTMLInputElement && focused.start !== null) {
        el.setSelectionRange(focused.start, focused.start);
      }
    }
    refreshIcons(content);
  };

  const loadList = async (): Promise<void> => {
    const state = statementsAtom.get();
    statementsAtom.set({ ...state, status: "loading", message: "" });
    try {
      // "Awaiting approval" is a view over several server statuses at once
      // (the list endpoint filters by one), so it is filtered here.
      const status = state.filter === "awaiting" || state.filter === "" ? undefined : state.filter;
      const res = await api.listStatements({
        status,
        source: state.source || undefined,
      });
      if (!res.success) throw new Error(res.error ?? "Could not list statements");
      let items = (res.data?.items ?? []) as StatementSummary[];
      if (state.filter === "awaiting") {
        items = items.filter((item) => AWAITING_STATUSES.has(item.status));
      }
      statementsAtom.set({
        ...statementsAtom.get(),
        items,
        status: "idle",
        message: "",
      });
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Failed to load statements: ${e}`,
      });
    }
    render();
    syncDropForm();
  };

  const loadFeeds = async (): Promise<void> => {
    try {
      const res = await api.listStatementFeeds();
      if (res.success && res.data) {
        feeds = res.data.items ?? [];
        render();
      }
    } catch {
      // The feed card is supplementary; a failure here must not hide the list.
    }
  };

  const loadDetail = async (id: string): Promise<void> => {
    statementsAtom.set({
      ...statementsAtom.get(),
      selectedId: id,
      detail: null,
      status: "loading",
      message: "",
    });
    render();
    try {
      const res = await api.getStatement(id);
      if (!res.success || !res.data) throw new Error(res.error ?? "Could not load statement");
      const detail = res.data;
      // Opening a statement pre-selects what it offers a checkbox for, for the
      // same reason select-all does: a selection the page cannot show as
      // ticked is one the user cannot undo.
      const pending = [...selectableLineIds([detail])];
      statementsAtom.set({
        ...statementsAtom.get(),
        detail,
        selectedLines: pending,
        status: "idle",
        message: "",
      });
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Failed to load statement: ${e}`,
      });
    }
    render();
  };

  /** Reads the per-line type/category controls, so an edit at import time wins
   *  over the parser's suggestion. */
  /** Opens the file review page for one dropped file. */
  const openFileReview = async (path: string): Promise<void> => {
    if (!path) return;
    statementsAtom.set({
      ...statementsAtom.get(),
      selectedId: null,
      detail: null,
      selectedLines: [],
      status: "loading",
      message: "",
      fileReview: { path, statements: [] },
    });
    rerender();
    try {
      const res = await api.getStatementFile(path);
      if (!res.success || !res.data) throw new Error(res.error ?? "Could not load the file");
      const statements = res.data.statements as StatementDetail[];
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "idle",
        message: "",
        fileReview: { path, statements },
        // Opening a file pre-selects everything it offers, which is also what
        // the first preview describes.
        selectedLines: [...selectableLineIds(statements)],
      });
      void runPreview();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        fileReview: null,

        preview: null,

        previewing: false,

        rootChoices: {},
        status: "error",
        message: `Failed to load the file: ${e}`,
      });
    }
    rerender();
  };

  /** The batch body for one file review: the same object the preview and the
   *  import are both given, so what is previewed is literally what is sent. */
  const fileBatch = (action: "import" | "skip"): StatementImportBatchEntry[] => {
    const state = statementsAtom.get();
    const review = state.fileReview;
    if (!review) return [];
    const lines = importLines(action);
    const byStatement = new Map<string, StatementImportLine[]>();
    for (const line of lines) {
      const owner = (review.statements as StatementDetail[]).find((detail) =>
        detail.lines.some((candidate) => candidate.id === line.id),
      );
      if (!owner) continue;
      const list = byStatement.get(owner.statement.id) ?? [];
      list.push(line);
      byStatement.set(owner.statement.id, list);
    }
    return [...byStatement.entries()].map(([id, lines]) => ({
      id,
      lines,
      autoLink: true,
      // An override picked in the review wins over whatever the import would
      // otherwise resolve, and the server honours it as the statement's
      // account for every line of it.
      ...(state.rootChoices[id] ? { rootId: state.rootChoices[id] } : {}),
    }));
  };

  /** Re-asks the server what the current selection would do.
   *
   *  Debounced: a preview loads every line of a statement to expand transfer
   *  pairs, and a 700-line T212 export re-previewed on every checkbox click
   *  would be wasteful. The request is also scoped to the file being reviewed
   *  rather than everything staged.
   *
   *  Out-of-order replies are dropped by token: ticking quickly starts several
   *  previews, and the last one asked for is the only one that describes what
   *  is on screen. */
  let previewToken = 0;
  let previewTimer: ReturnType<typeof setTimeout> | null = null;
  const schedulePreview = (): void => {
    if (previewTimer) clearTimeout(previewTimer);
    previewTimer = setTimeout(() => void runPreview(), 250);
  };

  const runPreview = async (): Promise<void> => {
    const state = statementsAtom.get();
    if (!state.fileReview) return;
    const batch = fileBatch("import");
    if (batch.length === 0) {
      statementsAtom.set({ ...statementsAtom.get(), preview: null, previewing: false });
      render();
      return;
    }
    const token = ++previewToken;
    statementsAtom.set({ ...statementsAtom.get(), previewing: true });
    render();
    try {
      const res = await api.previewStatements(batch);
      if (token !== previewToken) return;
      if (!res.success || !res.data) throw new Error(res.error ?? "Could not preview the import");
      statementsAtom.set({ ...statementsAtom.get(), preview: res.data, previewing: false });
      render();
    } catch (e) {
      if (token !== previewToken) return;
      // The page still works without a preview: the entries and their
      // checkboxes are local. Say what failed rather than showing stale
      // numbers as if they were current.
      statementsAtom.set({
        ...statementsAtom.get(),
        preview: null,
        previewing: false,
        status: "error",
        message: `Could not work out what this import would do: ${e}`,
      });
      render();
    }
  };

  /** "It is that account": writes this file's number onto an existing account.
   *
   *  The shortest way out of the state that prompted all this — an import
   *  about to create an account the user already has. Once the number is on
   *  it, the match is exact from then on and the suggestion machinery never
   *  has to be trusted again. */
  const adoptIdentity = async (
    accountId: string,
    source: string,
    externalId: string,
  ): Promise<void> => {
    const review = statementsAtom.get().fileReview;
    if (!review || !accountId || !source || !externalId) return;
    statementsAtom.set({ ...statementsAtom.get(), status: "saving", message: "" });
    rerender();
    try {
      const res = await api.setAccountIdentity({ id: accountId, source, externalId });
      if (!res.success) throw new Error(res.error ?? "Could not set the account number");
      await loadAccounts();
      // Re-open the file so the statements come back with their new
      // `resolvedAccountName`, then re-preview: the import's answer has
      // changed, so the summary must be asked again rather than patched.
      await openFileReview(review.path);
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "saved",
        message: `${externalId} now belongs to that account; this import will use it.`,
      });
      rerender();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: String(e),
      });
      rerender();
    }
  };

  /** Imports or skips the selected entries across every account of a file. */
  const runFileImport = async (action: "import" | "skip"): Promise<void> => {
    const review = statementsAtom.get().fileReview;
    if (!review || selectedSet().size === 0) return;
    const batch = fileBatch(action);
    if (batch.length === 0) return;
    const count = batch.reduce((sum, entry) => sum + entry.lines.length, 0);
    const message =
      action === "import"
        ? `${count} entr${count !== 1 ? "ies" : "y"} imported.`
        : `${count} entr${count !== 1 ? "ies" : "y"} skipped.`;
    statementsAtom.set({ ...statementsAtom.get(), status: "saving", message: "" });
    rerender();
    try {
      const res = await api.importStatements(batch);
      if (!res.success) throw new Error(res.error ?? "Import failed");
      statementsAtom.set({ ...statementsAtom.get(), selectedLines: [] });
      await openFileReview(review.path);
      statementsAtom.set({ ...statementsAtom.get(), status: "saved", message });
      rerender();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Import failed: ${e}`,
      });
      rerender();
    }
  };

  /** Soft-deletes statements, from the list or from a file review. */
  const deleteAccounts = async (ids: string[], label: string): Promise<void> => {
    if (ids.length === 0) return;
    if (!window.confirm(`Delete ${label}? Imported transactions are kept.`)) return;
    const state = statementsAtom.get();
    statementsAtom.set({ ...state, status: "saving", message: "" });
    rerender();
    try {
      const res = await api.deleteStatements(ids);
      if (!res.success) throw new Error(res.error ?? "Delete failed");
      const deleted = res.data?.deleted ?? [];
      const message = `${deleted.length} statement${deleted.length !== 1 ? "s" : ""} deleted.`;
      if (state.fileReview) {
        const remaining = (state.fileReview.statements as StatementDetail[]).filter(
          (detail) => !deleted.includes(detail.statement.id),
        );
        if (remaining.length === 0) {
          statementsAtom.set({
            ...statementsAtom.get(),
            fileReview: null,

            preview: null,

            previewing: false,

            rootChoices: {},
            selectedLines: [],
          });
          await loadList();
        } else {
          await openFileReview(state.fileReview.path);
        }
      } else {
        await loadList();
      }
      statementsAtom.set({
        ...statementsAtom.get(),
        selectedStatements: [],
        status: "saved",
        message,
      });
      rerender();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Delete failed: ${e}`,
      });
      rerender();
    }
  };

  /** Imports every pending entry of the statements picked on the list page. */
  const bulkImportSelected = async (): Promise<void> => {
    const state = statementsAtom.get();
    if (state.selectedStatements.length === 0) return;
    statementsAtom.set({ ...state, status: "saving", message: "" });
    rerender();
    try {
      const details = await Promise.all(
        state.selectedStatements.map((id) => api.getStatement(id)),
      );
      const statements = details
        .filter((res) => res.success && res.data)
        .map((res) => res.data as StatementDetail)
        .map((detail) => ({
          id: detail.statement.id,
          lines: detail.lines
            // An entry whose import failed is retried too: it is the one the
            // user wants to try again, and the server books it the same way.
            .filter((line) => isImportable(line))
            .map((line) => ({ id: line.id, action: "import" as const })),
          autoLink: true,
        }))
        .filter((entry) => entry.lines.length > 0);
      if (statements.length === 0) throw new Error("nothing to import in the selected statements");
      const res = await api.importStatements(statements);
      if (!res.success) throw new Error(res.error ?? "Import failed");
      await loadList();
      statementsAtom.set({
        ...statementsAtom.get(),
        selectedStatements: [],
        status: "saved",
        message: `Imported ${statements.length} statement${statements.length !== 1 ? "s" : ""}.`,
      });
      rerender();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Import failed: ${e}`,
      });
      rerender();
    }
  };

  const importLines = (action: "import" | "skip"): StatementImportLine[] => {
    const selected = selectedSet();
    return [...selected].map((id) => {
      const type = content.querySelector<HTMLSelectElement>(`[data-type-for="${CSS.escape(id)}"]`)?.value;
      const category = content.querySelector<HTMLInputElement>(`[data-category-for="${CSS.escape(id)}"]`)?.value.trim();
      const counterpart = content.querySelector<HTMLSelectElement>(
        `[data-counterpart-for="${CSS.escape(id)}"]`,
      )?.value;
      return {
        id,
        action,
        ...(action === "import" && type ? { type: type as StatementImportLine["type"] } : {}),
        ...(action === "import" && category ? { category } : {}),
        // An explicit counterpart makes the row a real transfer; without one
        // the server books it as an expense/income rather than inventing an
        // account.
        ...(action === "import" && counterpart ? { counterpartAccountId: counterpart } : {}),
      };
    });
  };

  const runImport = async (lines: StatementImportLine[]): Promise<void> => {
    const state = statementsAtom.get();
    if (!state.selectedId) return;
    statementsAtom.set({ ...state, status: "saving", message: "" });
    render();
    try {
      const res = await api.importStatement({
        id: state.selectedId,
        lines,
        autoLink: true,
      });
      if (!res.success) throw new Error(res.error ?? "Import failed");
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "saved",
        message: "Statement imported into draft transactions.",
      });
      await loadDetail(state.selectedId);
      statementsAtom.set({ ...statementsAtom.get(), status: "saved", message: "Statement imported into draft transactions." });
      render();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Import failed: ${e}`,
      });
      render();
    }
  };

  const scan = async (): Promise<void> => {
    statementsAtom.set({ ...statementsAtom.get(), status: "saving", message: "" });
    render();
    try {
      const res = await api.scanStatements();
      if (!res.success) throw new Error(res.error ?? "Scan failed");
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "saved",
        message: "Watch folders scanned.",
      });
      await loadList();
      await loadFeeds();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Scan failed: ${e}`,
      });
      render();
    }
  };

  const syncFeed = async (): Promise<void> => {
    statementsAtom.set({ ...statementsAtom.get(), status: "saving", message: "" });
    render();
    try {
      const res = await api.syncStatementFeed("trading212");
      if (!res.success) throw new Error(res.error ?? "Sync failed");
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "saved",
        message: "Trading 212 synced.",
      });
      await loadList();
      await loadFeeds();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `Trading 212 sync failed: ${e}`,
      });
      render();
    }
  };

  const mutateStatement = async (kind: "ignore" | "delete"): Promise<void> => {
    const state = statementsAtom.get();
    if (!state.selectedId) return;
    if (kind === "delete" && !window.confirm("Delete this staged statement? Imported transactions are kept.")) {
      return;
    }
    statementsAtom.set({ ...state, status: "saving", message: "" });
    render();
    try {
      const res =
        kind === "ignore"
          ? await api.ignoreStatement(state.selectedId)
          : await api.deleteStatement(state.selectedId);
      if (!res.success) throw new Error(res.error ?? "Request failed");
      statementsAtom.set({
        ...statementsAtom.get(),
        selectedId: null,
        detail: null,
        // A statement deleted from its own detail page may have been opened
        // from a file review; that snapshot is stale now, so return to the
        // list rather than showing a ghost account.
        fileReview: null,

        preview: null,

        previewing: false,

        rootChoices: {},
        selectedLines: [],
        status: "saved",
        message: kind === "ignore" ? "Statement ignored." : "Statement deleted.",
      });
      await loadList();
    } catch (e) {
      statementsAtom.set({
        ...statementsAtom.get(),
        status: "error",
        message: `${kind === "ignore" ? "Ignore" : "Delete"} failed: ${e}`,
      });
      render();
    }
  };

  // Record per-line edits as they are made, so a rebuild cannot lose them.
  // `input` rather than `change`: a category half-typed when a preview lands
  // is exactly the case that used to be dropped.
  const recordLineEdit = (target: HTMLElement): void => {
    const el = target as HTMLInputElement | HTMLSelectElement;
    const pairs: [string, "type" | "category" | "counterpart"][] = [
      ["data-type-for", "type"],
      ["data-category-for", "category"],
      ["data-counterpart-for", "counterpart"],
    ];
    for (const [attribute, field] of pairs) {
      const id = el.getAttribute(attribute);
      if (!id) continue;
      lineEdits[id] = { ...lineEdits[id], [field]: el.value };
      return;
    }
  };
  root.addEventListener("input", (event) => recordLineEdit(event.target as HTMLElement));

  root.addEventListener("change", (event) => {
    const target = event.target as HTMLElement;
    recordLineEdit(target);
    if (target.matches("[data-drop-input]")) {
      const input = target as HTMLInputElement;
      pickedFiles = [...(input.files ?? [])];
      syncDropForm();
      return;
    }
    if (target.matches("[data-statement-check]")) {
      const checkbox = target as HTMLInputElement;
      const id = checkbox.dataset.statementCheck as string;
      const state = statementsAtom.get();
      const next = new Set(state.selectedStatements);
      if (checkbox.checked) next.add(id);
      else next.delete(id);
      statementsAtom.set({ ...state, selectedStatements: [...next] });
      render();
      return;
    }
    if (target.matches("[data-file-check]")) {
      const checkbox = target as HTMLInputElement;
      const key = checkbox.dataset.fileCheck as string;
      const state = statementsAtom.get();
      const group = groupStatements(state.items as StatementSummary[]).find((g) => g.key === key);
      if (!group) return;
      const next = new Set(state.selectedStatements);
      for (const statement of group.statements) {
        if (checkbox.checked) next.add(statement.id);
        else next.delete(statement.id);
      }
      statementsAtom.set({ ...state, selectedStatements: [...next] });
      render();
      return;
    }
    // One account group's checkbox covers every statement feeding it, which is
    // more than one when two files share an account number.
    if (target.matches("[data-group-check]")) {
      const checkbox = target as HTMLInputElement;
      const ids = new Set((checkbox.dataset.groupCheck ?? "").split(",").filter(Boolean));
      const state = statementsAtom.get();
      const review = (state.fileReview?.statements as StatementDetail[] | undefined) ?? [];
      // Selectability is a property of the whole file (a transfer pair can
      // straddle two of its accounts), so the set is computed over every
      // statement and then narrowed to this group's.
      const selectable = selectableLineIds(review);
      const next = new Set(state.selectedLines);
      for (const detail of review) {
        if (!ids.has(detail.statement.id)) continue;
        for (const line of detail.lines) {
          if (!selectable.has(line.id)) continue;
          if (checkbox.checked) next.add(line.id);
          else next.delete(line.id);
        }
      }
      statementsAtom.set({ ...state, selectedLines: [...next] });
      render();
      schedulePreview();
      return;
    }
    // The institution an account group's entries go under; the server picks
    // the account inside it. Applies to every statement of the group, and
    // re-previews so the summary catches up.
    if (target.matches("[data-root-choice]")) {
      const select = target as HTMLSelectElement;
      const ids = (select.dataset.rootChoice ?? "").split(",").filter(Boolean);
      const state = statementsAtom.get();
      const overrides = { ...state.rootChoices };
      for (const id of ids) {
        if (select.value) overrides[id] = select.value;
        else delete overrides[id];
      }
      statementsAtom.set({ ...state, rootChoices: overrides });
      render();
      schedulePreview();
      return;
    }
    if (target.matches("[data-filter='status']")) {
      statementsAtom.set({
        ...statementsAtom.get(),
        filter: (target as HTMLSelectElement).value,
      });
      void loadList();
      return;
    }
    if (target.matches("[data-filter='source']")) {
      statementsAtom.set({
        ...statementsAtom.get(),
        source: (target as HTMLSelectElement).value,
      });
      void loadList();
      return;
    }
    if (target.matches("[data-line-id]")) {
      const checkbox = target as HTMLInputElement;
      const id = checkbox.dataset.lineId as string;
      const state = statementsAtom.get();
      const next = new Set(state.selectedLines);
      if (checkbox.checked) next.add(id);
      else next.delete(id);

      // A matched pair is one transfer. When both sides are staged in this
      // statement, selecting one selects the other so the review and the
      // server agree. A counterpart in another statement is left out: the
      // server expands the pair itself, and sending a foreign line id here
      // would be rejected as "not in this statement".
      const detail = state.detail as StatementDetail | null;
      const match = detail?.matches.find(
        (m) => m.status !== "dismissed" && (m.debitLineId === id || m.creditLineId === id),
      );
      if (match) {
        const other = match.debitLineId === id ? match.creditLineId : match.debitLineId;
        if (detail?.lines.some((line) => line.id === other)) {
          if (checkbox.checked) next.add(other);
          else next.delete(other);
        }
      }

      statementsAtom.set({ ...state, selectedLines: [...next] });
      render();
      schedulePreview();
    }
  });

  root.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const statementButton = target.closest<HTMLElement>("[data-statement-id]");
    // A row carrying its own action (the delete button) is not a navigation.
    if (statementButton?.dataset.statementId && !statementButton.closest("[data-action]")) {
      void loadDetail(statementButton.dataset.statementId);
      return;
    }
    const actionEl = target.closest<HTMLElement>("[data-action]");
    const action = actionEl?.dataset.action;
    switch (action) {
      case "statements-back": {
        statementsAtom.set({
          ...statementsAtom.get(),
          selectedId: null,
          detail: null,
          selectedLines: [],
          status: "idle",
          message: "",
        });
        render();
        void loadList();
        return;
      }
      case "file-back":
        statementsAtom.set({
          ...statementsAtom.get(),
          fileReview: null,

          preview: null,

          previewing: false,

          rootChoices: {},
          selectedId: null,
          detail: null,
          selectedLines: [],
          status: "idle",
          message: "",
        });
        render();
        void loadList();
        return;
      case "open-file":
        void openFileReview(actionEl?.dataset.filePath ?? "");
        return;
      case "adopt-identity":
        void adoptIdentity(
          actionEl?.dataset.accountId ?? "",
          actionEl?.dataset.source ?? "",
          actionEl?.dataset.externalId ?? "",
        );
        return;
      case "file-import":
        void runFileImport("import");
        return;
      case "file-skip":
        void runFileImport("skip");
        return;
      case "delete-account":
        void deleteAccounts(
          [actionEl?.dataset.statementId ?? ""].filter(Boolean),
          "this statement",
        );
        return;
      case "bulk-import":
        void bulkImportSelected();
        return;
      case "bulk-delete": {
        const count = statementsAtom.get().selectedStatements.length;
        void deleteAccounts(
          statementsAtom.get().selectedStatements,
          `${count} statement${count !== 1 ? "s" : ""}`,
        );
        return;
      }
      case "bulk-clear":
        statementsAtom.set({ ...statementsAtom.get(), selectedStatements: [] });
        render();
        return;
      case "refresh":
        void loadList();
        return;
      case "scan":
        void scan();
        return;
      case "choose-statement-files":
        content.querySelector<HTMLInputElement>("[data-drop-input]")?.click();
        return;
      case "drop-statement-files":
        void dropStatementFiles();
        return;
      case "sync-feed":
        void syncFeed();
        return;
      case "select-all-statements": {
        // Top-level equivalent of "select-all" within a file: picks every
        // statement in the current (filtered) view that still has entries to
        // import -- pending ones, and ones whose import failed and can be
        // retried -- so the bulk import/delete bar below can act on all of
        // them in one shot, across every file group.
        const state = statementsAtom.get();
        const ids = (state.items as StatementSummary[])
          .filter((s) => s.pendingCount > 0 || s.errorCount > 0)
          .map((s) => s.id);
        statementsAtom.set({ ...state, selectedStatements: ids });
        render();
        return;
      }
      case "select-all": {
        // Selects every entry the page offers a checkbox for -- not every
        // pending line. The two differ: a transfer row ticks one line for two, and a
        // transfer whose counterpart is already settled has no checkbox, so
        // selecting those would inflate "Import selected (N)" past the ticks
        // actually on screen.
        const state = statementsAtom.get();
        const review = state.fileReview
          ? (state.fileReview.statements as StatementDetail[])
          : state.detail
            ? [state.detail as StatementDetail]
            : null;
        if (!review) return;
        statementsAtom.set({ ...state, selectedLines: [...selectableLineIds(review)] });
        render();
        schedulePreview();
        return;
      }
      case "select-none":
        statementsAtom.set({ ...statementsAtom.get(), selectedLines: [] });
        render();
        schedulePreview();
        return;
      case "import-selected":
        void runImport(importLines("import"));
        return;
      case "import-all":
        void runImport([]);
        return;
      case "skip-selected":
        void runImport(importLines("skip"));
        return;
      case "ignore-statement":
        void mutateStatement("ignore");
        return;
      case "delete-statement":
        void mutateStatement("delete");
        return;
      default:
        return;
    }
  });

  const rerender = (): void => {
    render();
    syncDropForm();
  };

  render();
  void loadList();
  void loadFeeds();
  void loadAccounts();
  const unsubscribe = statementsAtom.subscribe(rerender);
  return () => unsubscribe();
}
