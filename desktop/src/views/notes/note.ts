import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type Note, type Tag } from "../../lib/api";
import { formatAddress, goTo, NEW_ITEM } from "../../lib/address";
import { el, escapeHtml } from "../../lib/dom";
import { guardForm } from "../../lib/leave";
import { clipLength, shortWhen } from "../../lib/library";
import { markdownHtml } from "../../lib/markdown";
import { confirmDialog, toast } from "../../lib/overlay";
import { listState, neighbours } from "../../ui/listState";
import { button, emptyList, errorText, path, problem } from "../../ui/parts";
import { headHtml, rememberedView, rememberView, switchHtml } from "../../ui/review";
import { tagDot } from "../tags";

type Look = "read" | "write" | "both";
const LOOKS: [Look, string][] = [
  ["read", "Read"],
  ["write", "Write"],
  ["both", "Both"],
];

interface Draft {
  title: string;
  body: string;
  tags: { id: string | null; name: string; color: number | null }[];
}

const draftOf = (n: Note | null): Draft => ({
  title: n?.title ?? "",
  body: n?.body ?? "",
  tags: (n?.tags ?? []).map((t) => ({ id: t.id, name: t.name, color: t.color })),
});

/** One note: read it, write it in Markdown, or both side by side. Saving goes
 *  through the server, which rewrites the note's Markdown file too. */
export function mountNote(root: HTMLElement, id: string): () => void {
  const creating = id === NEW_ITEM;
  let note: Note | null = null;
  let saved = draftOf(null);
  let draft = draftOf(null);
  let tags: Tag[] = [];
  let look: Look = creating ? "write" : (rememberedView("notes", LOOKS.map(([v]) => v), "read") as Look);
  let busy = false;
  let closed = false;

  const view = el(`<div class="rv-page lib-page"></div>`);
  root.replaceChildren(view);
  const dirty = (): boolean => JSON.stringify(draft) !== JSON.stringify(saved);
  const release = guardForm(dirty);
  const $ = <E extends HTMLElement>(selector: string): E => view.querySelector(selector) as E;

  // ---- Drawing ----

  const head = (): string => {
    const { previous, next } = creating ? { previous: null, next: null } : neighbours(listState("notes").order, id);
    return headHtml({
      list: "Notes",
      href: formatAddress({ view: "notes", item: null }),
      title: creating ? "New note" : note?.title || "Untitled",
      place: note ? `Changed ${shortWhen(note.updatedAt).replace(/^Today/, "today")}` : "",
      previous,
      next,
      main: [{ label: "Save", kind: "main", action: "save", disabled: true }],
      view: switchHtml("look", LOOKS, look, "Show the note"),
      actions: creating
        ? []
        : [
            { label: "Open the file", action: "file" },
            { label: "Copy as Markdown", action: "copy" },
            { label: "Delete", kind: "danger", action: "delete" },
          ],
    });
  };

  const tagsHtml = (): string =>
    draft.tags
      .map(
        (t, i) =>
          `<span class="lib-chip">${tagDot(t.color)}${escapeHtml(t.name)}<button type="button" class="lib-untag" data-action="untag" data-i="${i}" aria-label="Remove ${escapeHtml(t.name)}">×</button></span>`,
      )
      .join("");

  const draw = (failure = ""): void => {
    if (!creating && !note) {
      view.innerHTML = `<div class="rv-bar">${path("Notes", formatAddress({ view: "notes", item: null }), failure ? "Not loaded" : "Not found")}</div><div class="lib-gap">${failure ? problem(failure) : emptyList("This note no longer exists", "It may have been deleted on the phone.")}</div>`;
      return;
    }
    const clips = note?.clips ?? [];
    view.innerHTML = `
      ${head()}
      <div data-slot="problem">${problem(failure)}</div>
      <div class="lib-meta">
        <input class="ui-field lib-title" aria-label="Title" placeholder="Title" value="${escapeHtml(draft.title)}" />
        <div class="lib-row"><small>Tags</small><span class="lib-chips" data-slot="tags">${tagsHtml()}</span>
          <input class="ui-field lib-add" list="lib-tag-names" aria-label="Add a tag" placeholder="Add a tag" />
          <datalist id="lib-tag-names">${tags.map((t) => `<option value="${escapeHtml(t.name)}"></option>`).join("")}</datalist></div>
        ${clips.length ? `<div class="lib-row"><small>Voice</small><span class="lib-chips">${clips.map((c) => `<span data-clip-slot="${escapeHtml(c.id)}">${button({ label: `Play ${clipLength(c.durationMs)}`, action: "play", data: { clip: c.id } })}</span>`).join("")}</span><small>Recorded on the phone</small></div>` : ""}
      </div>
      <div class="lib-body" data-look="${look}">
        <textarea class="lib-source" aria-label="The note, in Markdown" spellcheck="true" placeholder="Write in Markdown: # a heading, - a list, **bold**">${escapeHtml(draft.body)}</textarea>
        <div class="lib-read lib-md" data-slot="read"></div>
      </div>
      <footer class="lib-foot"><small data-slot="file"></small>${note ? `<small>Made ${escapeHtml(shortWhen(note.createdAt).replace(/^Today/, "today"))}</small>` : ""}<span class="rv-space"></span><small>Ctrl+S saves</small></footer>`;
    preview();
    changed();
    if (note) void showFile();
  };

  const preview = (): void => {
    const read = $("[data-slot='read']");
    if (!read) return;
    read.innerHTML = draft.body.trim() ? markdownHtml(draft.body) : `<p class="ui-note">Nothing written yet.</p>`;
  };

  /** Save is on only while there is something new to save. */
  const changed = (): void => {
    const save = view.querySelector<HTMLButtonElement>("[data-action='save']");
    if (save) save.disabled = busy || !dirty() || (!draft.title.trim() && !draft.body.trim());
  };

  const showFile = async (): Promise<void> => {
    const file = await api.noteFile(id).catch(() => null);
    const slot = view.querySelector("[data-slot='file']");
    if (slot && !closed) slot.textContent = file ? `File: ${file.replace(/^\/home\/[^/]+/, "~")}` : "";
  };

  // ---- Loading and saving ----

  const load = async (): Promise<void> => {
    const [res, tagRes] = await Promise.all([api.readNote(id), api.listTags().catch(() => null)]);
    tags = tagRes?.success && tagRes.data ? tagRes.data : [];
    if (closed) return;
    if (!res.success && !/not found/i.test(res.error ?? "")) {
      draw(`Could not load this note: ${res.error ?? "no answer"}`);
      return;
    }
    note = res.success ? (res.data ?? null) : null;
    saved = draftOf(note);
    draft = draftOf(note);
    draw();
  };

  const save = async (): Promise<void> => {
    if (busy || !dirty()) return;
    busy = true;
    changed();
    try {
      const res = await api.saveNote({ id: creating ? null : id, title: draft.title.trim(), body: draft.body, tags: draft.tags.map(({ id: tagId, name }) => ({ id: tagId, name })) });
      if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
      if (closed) return;
      saved = draft;
      if (creating) {
        release();
        // In place of "new", so going back does not reopen an empty note.
        window.location.replace(formatAddress({ view: "notes", item: res.data }));
        return;
      }
      busy = false;
      await load();
      toast("Saved", "ok");
    } catch (e) {
      busy = false;
      $("[data-slot='problem']").innerHTML = problem(`Not saved: ${errorText(e)}`);
      changed();
    }
  };

  const addTag = (input: HTMLInputElement): void => {
    const name = input.value.trim();
    input.value = "";
    if (!name || draft.tags.some((t) => t.name.toLowerCase() === name.toLowerCase())) return;
    const known = tags.find((t) => t.name.toLowerCase() === name.toLowerCase());
    draft = { ...draft, tags: [...draft.tags, known ? { id: known.id, name: known.name, color: known.color } : { id: null, name, color: null }] };
    $("[data-slot='tags']").innerHTML = tagsHtml();
    changed();
  };

  const play = async (clip: string): Promise<void> => {
    const slot = view.querySelector<HTMLElement>(`[data-clip-slot='${CSS.escape(clip)}']`);
    const res = await api.noteClip(clip).catch((e) => ({ success: false, error: errorText(e), data: null }));
    if (!slot || closed) return;
    if (!res.success || !res.data) {
      toast(`Could not play the clip: ${res.error ?? "no answer"}`, "err");
      return;
    }
    slot.innerHTML = `<audio controls autoplay src="${escapeHtml(res.data)}"></audio>`;
  };

  const remove = async (): Promise<void> => {
    if (!(await confirmDialog("Delete this note?", "It goes from the phone and from the notes folder too."))) return;
    const res = await api.deleteNote(id).catch((e) => ({ success: false, error: errorText(e) }));
    if (!res.success) {
      $("[data-slot='problem']").innerHTML = problem(`Not deleted: ${res.error ?? "no answer"}`);
      return;
    }
    saved = draft;
    goTo("notes");
  };

  // ---- Interaction ----

  view.addEventListener("input", (event) => {
    const target = event.target as HTMLElement;
    if (target.matches(".lib-title")) draft = { ...draft, title: (target as HTMLInputElement).value };
    else if (target.matches(".lib-source")) {
      draft = { ...draft, body: (target as HTMLTextAreaElement).value };
      preview();
    } else return;
    changed();
  });

  view.addEventListener("change", (event) => {
    const target = event.target as HTMLElement;
    if (target.matches(".lib-add")) addTag(target as HTMLInputElement);
  });

  view.addEventListener("keydown", (event) => {
    const target = event.target as HTMLElement;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      void save();
    } else if (event.key === "Enter" && target.matches(".lib-add")) {
      event.preventDefault();
      addTag(target as HTMLInputElement);
    }
  });

  view.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const external = target.closest<HTMLAnchorElement>("a[data-external]");
    if (external) {
      event.preventDefault();
      void openUrl(external.href);
      return;
    }
    const b = target.closest<HTMLElement>("[data-action]");
    if (!b) return;
    const action = b.dataset.action;
    if (action === "save") void save();
    else if (action === "look") {
      look = b.dataset.value as Look;
      if (!creating) rememberView("notes", look);
      view.querySelectorAll<HTMLElement>("[data-action='look']").forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
      $(".lib-body").dataset.look = look;
      if (look !== "read") $<HTMLTextAreaElement>(".lib-source").focus();
    } else if (action === "untag") {
      draft = { ...draft, tags: draft.tags.filter((_, i) => i !== Number(b.dataset.i)) };
      $("[data-slot='tags']").innerHTML = tagsHtml();
      changed();
    } else if (action === "play") void play(b.dataset.clip!);
    else if (action === "step" && b.dataset.to) goTo("notes", b.dataset.to);
    else if (action === "file")
      void api.openNoteFile(id).then((r) => {
        if (!r.success) toast(r.error ?? "Could not open the file", "err");
      });
    else if (action === "copy")
      void navigator.clipboard.writeText(`# ${draft.title}\n\n${draft.body}`).then(
        () => toast("Copied", "ok"),
        () => toast("Could not copy", "err"),
      );
    else if (action === "delete") void remove();
  });

  if (creating) {
    api.listTags().then(
      (r) => {
        tags = r.success && r.data ? r.data : [];
        const names = view.querySelector("#lib-tag-names");
        if (names) names.innerHTML = tags.map((t) => `<option value="${escapeHtml(t.name)}"></option>`).join("");
      },
      () => {},
    );
    draw();
    $<HTMLInputElement>(".lib-title").focus();
  } else void load();

  return () => {
    closed = true;
    release();
  };
}
