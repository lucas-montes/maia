import { api, type Tag } from "../lib/api";
import { goTo } from "../lib/address";
import { escapeHtml } from "../lib/dom";
import { TAG_COLORS, tagCss } from "../lib/library";
import { listState } from "../ui/listState";
import { mountListPage } from "../ui/listPage";

async function load(): Promise<Tag[]> {
  const res = await api.listTags();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  return res.data;
}

/** A tag's dot; a tag without a color has an empty ring. */
export function tagDot(color: number | null): string {
  const css = tagCss(color);
  return `<i class="lib-dot"${css ? ` style="background:${css}"` : ""} aria-hidden="true"></i>`;
}

const count = (n: number, tag: Tag | null = null): string =>
  !n ? `<span class="ui-note">–</span>` : tag ? `<a href="#/notes" data-notes-tag="${escapeHtml(tag.id)}">${n}</a>` : String(n);

async function save(id: string | null, name: string, color: string | null): Promise<void> {
  const res = await api.saveTag({ id, name, color: color ? Number(color) : null });
  if (!res.success) throw new Error(res.error ?? "no answer");
}

/** Tags: shared with the phone; renamed and colored here, never deleted. */
export function mount(root: HTMLElement): () => void {
  // The notes count opens Notes showing only that tag's.
  const open = (event: Event): void => {
    const link = (event.target as HTMLElement).closest<HTMLElement>("[data-notes-tag]");
    if (!link) return;
    event.preventDefault();
    listState("notes").filters.tag = link.dataset.notesTag!;
    goTo("notes");
  };
  root.addEventListener("click", open);
  const dispose = mountListPage<Tag>(root, {
    view: "tags",
    title: "Tags",
    noun: ["tag", "tags"],
    id: (t) => t.id,
    load,
    text: (t) => t.name,
    columns: [
      { title: "Tag", sort: (t) => t.name, field: "name", cell: (t) => `<span class="lib-tag">${tagDot(t.color)}${escapeHtml(t.name)}</span>` },
      { title: "Color", field: "color", cell: (t) => `<span class="ui-note">${escapeHtml(TAG_COLORS.find(([c]) => tagCss(c) === tagCss(t.color))?.[1] ?? (t.color === null ? "None" : (tagCss(t.color) ?? "")))}</span>`, hide: "narrow" },
      { title: "Tasks", sort: (t) => t.taskCount, cell: (t) => count(t.taskCount), number: true },
      { title: "Goals", sort: (t) => t.goalCount, cell: (t) => count(t.goalCount), number: true },
      { title: "Notes", sort: (t) => t.noteCount, cell: (t) => count(t.noteCount, t), number: true },
    ],
    countNote: () => "shared with the phone",
    empty: { title: "No tags yet", how: "Make one with New tag, or on the phone." },
    create: "New tag",
    inPlace: {
      fields: (t) => [
        { name: "name", label: "Tag", value: t?.name ?? "", required: true, placeholder: "Name" },
        {
          name: "color",
          label: "Color",
          type: "select",
          value: t?.color === null || t?.color === undefined ? "" : String(TAG_COLORS.find(([c]) => tagCss(c) === tagCss(t.color))?.[0] ?? t.color),
          // A color made elsewhere stays a choice, so saving a new name keeps it.
          options: [
            ["", "No color"],
            ...TAG_COLORS.map(([c, name]): [string, string] => [String(c), name]),
            ...(t?.color != null && !TAG_COLORS.some(([c]) => tagCss(c) === tagCss(t.color)) ? [[String(t.color), "Its own color"] as [string, string]] : []),
          ],
        },
      ],
      create: (v) => save(null, String(v.name), v.color === null ? null : String(v.color)),
      update: (t, v) => save(t.id, String(v.name), v.color === null ? null : String(v.color)),
    },
  });
  return () => {
    root.removeEventListener("click", open);
    dispose();
  };
}
