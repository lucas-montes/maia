import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type SavedUrl } from "../lib/api";
import { escapeHtml, parseTags } from "../lib/dom";
import { linkHost, linkSource, shortWhen, tagWords } from "../lib/library";
import { mountListPage } from "../ui/listPage";

async function load(): Promise<SavedUrl[]> {
  const res = await api.listUrls();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  return res.data;
}

const ok = <T>(res: { success: boolean; error?: string | null; data?: T | null }): T | null | undefined => {
  if (!res.success) throw new Error(res.error ?? "no answer");
  return res.data;
};

/** Links: saved from Chrome, the phone or here. Opening one does not mark it read. */
export function mount(root: HTMLElement): () => void {
  return mountListPage<SavedUrl>(root, {
    view: "urls",
    title: "Links",
    noun: ["link", "links"],
    id: (u) => u.id,
    load,
    text: (u) => [u.title, u.url, parseTags(u.tags).join(" ")].filter(Boolean).join(" "),
    columns: [
      {
        title: "Link",
        field: "title",
        sort: (u) => u.title || linkHost(u.url),
        cell: (u) => `<span class="lib-link">${u.is_new ? `<i class="lib-new" role="img" aria-label="Not read"></i>` : `<i class="lib-new is-read" aria-hidden="true"></i>`}<span>${escapeHtml(u.title || linkHost(u.url))}</span></span>`,
      },
      { title: "Address", sort: (u) => linkHost(u.url), field: "url", cell: (u) => `<span class="ui-note lib-host" title="${escapeHtml(u.url)}">${escapeHtml(linkHost(u.url))}</span>` },
      { title: "Tags", sort: (u) => parseTags(u.tags).join(", "), field: "tags", cell: (u) => `<span class="lib-chips">${parseTags(u.tags).map((t) => `<span class="lib-chip">${escapeHtml(t)}</span>`).join("")}</span>`, hide: "narrow" },
      { title: "From", sort: (u) => linkSource(u.source), cell: (u) => `<span class="ui-note">${escapeHtml(linkSource(u.source))}</span>`, hide: "medium" },
      { title: "Saved", sort: (u) => Number(u.created_at), cell: (u) => `<span class="ui-note">${escapeHtml(shortWhen(Number(u.created_at)))}</span>`, number: true, hide: "narrow" },
    ],
    filters: [
      {
        name: "read",
        all: "All links",
        options: () => [
          ["new", "Not read"],
          ["read", "Read"],
        ],
        match: (u, value) => (value === "new") === u.is_new,
      },
    ],
    initialFilters: { read: "new" },
    countNote: (rows) => `${rows.filter((u) => u.is_new).length.toLocaleString()} not read`,
    empty: { title: "No links yet", how: "Save one with Save a link, or from Chrome or the phone." },
    create: "Save a link",
    rowButtons: (u) => [
      { label: "Open", action: "open" },
      { label: u.is_new ? "Mark read" : "Mark unread", action: "read" },
    ],
    onRowAction: async (action, u) => {
      if (action === "open") await openUrl(u.url);
      else if (action === "read") ok(await api.setUrlRead(u.id, u.is_new));
    },
    inPlace: {
      fields: (u) => [
        { name: "title", label: "Title", value: u?.title ?? "", placeholder: "Title, if it needs one" },
        {
          name: "url",
          label: "Address",
          value: u?.url ?? "",
          required: true,
          placeholder: "https://",
          check: (text) => (/^https?:\/\/\S+$/i.test(text) ? null : "Start with http:// or https://"),
        },
        { name: "tags", label: "Tags", value: u ? parseTags(u.tags).join(", ") : "", placeholder: "Words, with commas" },
      ],
      create: async (v) =>
        ok(await api.createUrl({ title: v.title === null ? null : String(v.title), url: String(v.url), source: "manual", tags: JSON.stringify(tagWords(String(v.tags ?? ""))) })),
      update: async (u, v) =>
        ok(await api.updateUrl({ id: u.id, title: v.title === null ? null : String(v.title), url: String(v.url), tags: JSON.stringify(tagWords(String(v.tags ?? ""))) })),
      remove: { consequence: () => "It goes from the phone too.", run: async (u) => ok(await api.deleteUrl(u.id)) },
    },
  });
}
