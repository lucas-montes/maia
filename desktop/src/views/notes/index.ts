import { api, type Note } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { shortWhen } from "../../lib/library";
import { firstLine } from "../../lib/markdown";
import { mountListPage } from "../../ui/listPage";
import { tagDot } from "../tags";
import { mountNote } from "./note";

export async function loadNotes(): Promise<Note[]> {
  const res = await api.listNotes();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  return res.data;
}

export function tagChips(tags: Note["tags"]): string {
  return `<span class="lib-chips">${tags.map((t) => `<span class="lib-chip">${tagDot(t.color)}${escapeHtml(t.name)}</span>`).join("")}</span>`;
}

/** Notes: a table; a note opens as its own page. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountNote(root, item);
  return mountListPage<Note>(root, {
    view: "notes",
    title: "Notes",
    noun: ["note", "notes"],
    id: (n) => n.id,
    load: loadNotes,
    text: (n) => [n.title, n.body, ...n.tags.map((t) => t.name)].join(" "),
    columns: [
      {
        title: "Note",
        sort: (n) => n.title || null,
        cell: (n) => `<span class="lib-note"><span>${escapeHtml(n.title || "Untitled")}</span><small>${escapeHtml(firstLine(n.body))}</small></span>`,
      },
      { title: "Tags", sort: (n) => n.tags.map((t) => t.name).sort().join(", "), cell: (n) => tagChips(n.tags), hide: "narrow" },
      { title: "Voice", sort: (n) => n.clips.length || null, cell: (n) => (n.clips.length ? `<span class="ui-note">${n.clips.length} clip${n.clips.length === 1 ? "" : "s"}</span>` : ""), hide: "medium" },
      { title: "Changed", sort: (n) => n.updatedAt, cell: (n) => `<span class="ui-note">${escapeHtml(shortWhen(n.updatedAt))}</span>`, number: true },
    ],
    filters: [
      {
        name: "tag",
        all: "All tags",
        options: (rows) => {
          const seen = new Map(rows.flatMap((n) => n.tags.map((t): [string, string] => [t.id, t.name])));
          return [...seen].sort((a, b) => a[1].localeCompare(b[1]));
        },
        match: (n, id) => n.tags.some((t) => t.id === id),
      },
    ],
    empty: { title: "No notes yet", how: "Write one with New note, or on the phone." },
    create: "New note",
  });
}
