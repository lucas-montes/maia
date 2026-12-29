import "../styles/history.css";
import { invoke } from "@tauri-apps/api/core";
import { formatAddress, goTo } from "../lib/address";
import type { Envelope } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { changeSentence, itemAddress, itemKindWords, itemLabel, undoWords, whenWords, whereWords, whoWords, type HistoryEntry, type HistoryPage } from "../lib/history";
import { confirmDialog, toast } from "../lib/overlay";
import { pagerHtml, wirePager } from "./pager";
import { button, errorText, problem, section } from "./parts";

/* The parts of the history every page uses: a change's row, its Undo, the
   way to open it and back, and an item's History section. */

export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const res = await invoke<Envelope<T>>(command, args);
  if (!res.success) throw new Error(res.error ?? "no answer");
  return res.data as T;
}

/** Where a change page was opened from, when not from the History list:
 *  an item's page, its words, and the changes listed there in order. */
export interface CameFrom {
  href: string;
  label: string;
  order: string[];
}
let cameFrom: CameFrom | null = null;

/** Opens one change, remembering the item page it is opened from. */
export function openChange(id: string, from: CameFrom | null): void {
  cameFrom = from;
  goTo("history", id);
}

/** Takes `e` back through the server route it names, after asking. True when done. */
export async function undoChange(e: HistoryEntry): Promise<boolean> {
  if (!e.undo) return false;
  const ok = await confirmDialog("Undo this change?", `${changeSentence(e)}. ${undoWords(e)}`.trim(), "Undo", "btn-primary");
  if (!ok) return false;
  try {
    await call("matching_request", { method: e.undo.method, path: e.undo.path, body: e.undo.method === "DELETE" ? null : {} });
    toast("Undone", "ok");
    return true;
  } catch (err) {
    toast(`Not undone: ${errorText(err)}`, "err");
    return false;
  }
}

/** "Rule", "gemma3:4b", "You · on the phone". */
export function whoHtml(e: HistoryEntry): string {
  const where = whereWords(e);
  return `${escapeHtml(whoWords(e))}${where ? ` <span class="ui-note">· ${escapeHtml(where)}</span>` : ""}`;
}

/** The item's name, linked to its page when it has one. */
export function itemHtml(e: HistoryEntry): string {
  const to = itemAddress(e.subjectTable, e.subjectId);
  const name = escapeHtml(itemLabel(e));
  return to ? `<a class="ui-link" href="${escapeHtml(formatAddress(to))}">${name}</a>` : name;
}

/** Undo, or when it was undone, or nothing. */
export function undoCell(e: HistoryEntry): string {
  if (e.undoneAt !== null) return `<span class="ui-note">Undone ${escapeHtml(whenWords(e.undoneAt))}</span>`;
  return e.undo ? button({ label: "Undo", action: "undo", data: { id: e.id } }) : "";
}

export const changeHref = (id: string): string => formatAddress({ view: "history", item: id });

/** The way back a change page was opened with, and forgets it. */
export function takeCameFrom(): CameFrom | null {
  const from = cameFrom;
  cameFrom = null;
  return from;
}

/** Remembers the way back for the change page about to open; null: History. */
export function setCameFrom(from: CameFrom | null): void {
  cameFrom = from;
}

/** Rows of an item's History section a page. */
const SECTION_ROWS = 6;

/** An item's History section, newest first, a few rows a page, with Undo.
 *  `back` is the item page itself, for the change pages opened from it;
 *  `changed` runs after an Undo, as the item changed too. */
export function mountHistorySection(
  holder: HTMLElement,
  item: { table: string; id: string },
  back: { href: string; label: string },
  changed?: () => void,
  title = "History",
): () => void {
  let closed = false;
  let page = 0;
  let data: HistoryPage | null = null;
  let failure = "";
  const box = el(`<div data-history-section></div>`);
  holder.append(box);

  const draw = (): void => {
    const rows = data?.rows ?? [];
    const pages = data ? Math.max(1, Math.ceil(data.total / SECTION_ROWS)) : 1;
    const table = rows.length
      ? `<table class="ui-table"><thead><tr><th scope="col">When</th><th scope="col">What changed</th><th scope="col">Who</th><th class="ui-row-actions"><span class="sr-only">Undo</span></th></tr></thead><tbody>${rows
          .map(
            (e) =>
              `<tr data-id="${escapeHtml(e.id)}"><td class="ui-note">${escapeHtml(whenWords(e.at))}</td><td><a href="${escapeHtml(changeHref(e.id))}" data-open="${escapeHtml(e.id)}">${escapeHtml(changeSentence(e))}</a></td><td>${whoHtml(e)}</td><td class="ui-row-actions"><div>${undoCell(e)}</div></td></tr>`,
          )
          .join("")}</tbody></table>${data ? pagerHtml(page, pages, data.total, SECTION_ROWS) : ""}`
      : data
        ? `<p class="ui-note">No changes recorded yet.</p>`
        : "";
    box.innerHTML = section(title, problem(failure) + table, `<a class="ui-link" href="${escapeHtml(formatAddress({ view: "history", item: null }))}">All history</a>`);
  };

  const load = async (): Promise<void> => {
    try {
      data = await call<HistoryPage>("item_history", { table: item.table, id: item.id, filter: { page: page + 1, perPage: SECTION_ROWS } });
      failure = "";
    } catch (e) {
      failure = `Could not load the history: ${errorText(e)}`;
    }
    if (!closed) draw();
  };

  box.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const open = target.closest<HTMLElement>("[data-open]")?.dataset.open;
    if (open) {
      event.preventDefault();
      openChange(open, { ...back, order: (data?.rows ?? []).map((e) => e.id) });
      return;
    }
    const undo = target.closest<HTMLElement>("[data-action='undo']")?.dataset.id;
    const entry = data?.rows.find((e) => e.id === undo);
    if (entry)
      void undoChange(entry).then((done) => {
        if (!done || closed) return;
        if (changed) changed();
        else void load();
      });
  });
  const unPager = wirePager(box, {
    pages: () => (data ? Math.max(1, Math.ceil(data.total / SECTION_ROWS)) : 1),
    turn: (p) => {
      page = p;
      void load();
    },
  });

  void load();
  return () => {
    closed = true;
    unPager();
    box.remove();
  };
}

/** The item, linked, and what kind it is when its name does not say. */
export function itemCell(e: HistoryEntry): string {
  return e.subjectLabel ? `${itemHtml(e)} <span class="ui-note">${escapeHtml(itemKindWords(e.subjectTable))}</span>` : itemHtml(e);
}
