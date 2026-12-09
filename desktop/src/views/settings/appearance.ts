import { api } from "../../lib/api";
import { appearanceAtom, chosenPalette, customColors, slotName, type Appearance, type Mode } from "../../lib/appearance";
import { el, escapeHtml } from "../../lib/dom";
import { confirmDialog } from "../../lib/overlay";
import { CUSTOM_ID, DARK_PALETTES, DEFAULT_BASE16, LIGHT_PALETTES, paletteFromBase16, parseBase16, parseHex, type Brightness, type Palette } from "../../lib/palettes";
import { button, errorText, notice, problem } from "../../ui/parts";
import { strip } from "./rows";

const MODES: [Mode, string][] = [["system", "Follow the system"], ["dark", "Dark"], ["light", "Light"]];

/** What each base16 color is used for; the others are kept but not used yet. */
const USES: Record<Brightness, Record<number, string>> = {
  dark: { 0: "Background, text on color", 1: "Cards and fields", 2: "Buttons, selection, lines", 3: "Outlines", 4: "Second chart color", 5: "Text", 8: "Danger", 9: "Accent", 11: "Waiting for you", 15: "Done" },
  light: { 0: "Text, text on color", 3: "Lines", 5: "Cards and fields", 6: "Background", 8: "Danger", 9: "Accent", 11: "Waiting for you", 15: "Done" },
};

const customKey = (b: Brightness): "customDark" | "customLight" => (b === "dark" ? "customDark" : "customLight");

/** Only what differs from the default, so the rest keeps following it. */
export function changedSlots(colors: readonly string[]): Record<string, string> {
  return Object.fromEntries(colors.flatMap((c, i) => (c === DEFAULT_BASE16[i] ? [] : [[slotName(i), c.slice(1)]])));
}

/** Settings › Appearance. A choice shows at once and is saved as it is made. */
export function mountAppearance(root: HTMLElement): () => void {
  const view = el(`<div></div>`);
  root.replaceChildren(view);
  let failure = "";
  /** The custom palette a scheme is being pasted into. */
  let pasting: Brightness | null = null;
  /** The custom color being changed; the accent to begin with. */
  const picked: Record<Brightness, number> = { dark: 9, light: 9 };

  const tile = (b: Brightness, p: Palette, chosen: boolean): string =>
    `<button type="button" class="set-tile" aria-pressed="${chosen}" data-palette="${escapeHtml(p.id)}" data-brightness="${b}" style="--t-bg:${p.bg};--t-fg:${p.fg};--t-surface:${p.surface}">
      <span class="set-picture" aria-hidden="true"><i></i><span><i></i><span>${[p.accent, p.success, p.danger].map((c) => `<i style="background:${c}"></i>`).join("")}</span></span></span>
      <span>${escapeHtml(p.name)}</span>
    </button>`;

  const palettes = (a: Appearance, b: Brightness): string => {
    const custom = paletteFromBase16(customColors(a, b), b);
    const chosen = chosenPalette(a, b);
    return strip(
      b === "dark" ? "Dark colors" : "Light colors",
      chosen.name,
      `<div class="set-tiles">${[custom, ...(b === "dark" ? DARK_PALETTES : LIGHT_PALETTES)].map((p) => tile(b, p, p.id === chosen.id)).join("")}</div>`,
    );
  };

  const editor = (a: Appearance, b: Brightness): string => {
    if (chosenPalette(a, b).id !== CUSTOM_ID) return "";
    const colors = customColors(a, b);
    const use = (i: number): string => USES[b][i] ?? "Not used yet";
    const swatches = colors.map(
      (c, i) => `<button type="button" aria-pressed="${i === picked[b]}" aria-label="${slotName(i)}, ${use(i)}" title="${slotName(i)}: ${use(i)}" data-pick="${i}" data-brightness="${b}" style="background:${c}"></button>`,
    );
    const at = picked[b];
    const slot = `<div class="set-slot">
        <input type="color" value="${colors[at]}" data-slot-color="${at}" data-brightness="${b}" aria-label="Pick ${slotName(at)}" />
        <span>${slotName(at)}<small>${use(at)}</small></span>
        <input class="ui-field" value="${colors[at].slice(1)}" data-slot-hex="${at}" data-brightness="${b}" aria-label="${slotName(at)} as hex" maxlength="7" spellcheck="false" />
        <div class="ui-actions">${button({ label: "Paste base16", action: "paste", data: { brightness: b } })}${button({ label: "Reset", action: "reset", data: { brightness: b }, disabled: Object.keys(changedSlots(colors)).length === 0 })}</div>
      </div>`;
    const paste = `<div class="ui-labelled">
        <label for="paste-scheme">A base16 scheme, as Nix or YAML</label>
        <textarea class="ui-field" id="paste-scheme" rows="6" spellcheck="false" placeholder="base00 = &quot;282a36&quot;;"></textarea>
        <span class="ui-error" data-slot="paste-error"></span>
        <div class="ui-actions">${button({ label: "Cancel", action: "paste-cancel" })}${button({ label: "Use these colors", kind: "main", action: "paste-apply" })}</div>
      </div>`;
    return strip(`Custom ${b} colors`, "Pick a color to change it.", `<div class="set-swatches">${swatches.join("")}</div>${slot}${pasting === b ? paste : ""}`);
  };

  const render = (): void => {
    const { appearance: a, path: file, readOnly, error } = appearanceAtom.get();
    const focused = document.activeElement instanceof HTMLElement && view.contains(document.activeElement) ? focusKey(document.activeElement) : null;
    view.innerHTML = `
      ${readOnly ? notice(`<span>These colors are managed outside the app, in <code>${escapeHtml(file)}</code>. Change them there, then reopen Maia.</span>`) : ""}
      ${error ? problem(`The file could not be read, so the default colors are shown. Fix or delete it, then reopen Maia. ${error}`) : ""}
      ${problem(failure)}
      <fieldset class="set-fieldset" ${readOnly || error ? "disabled" : ""}>
        ${strip("Light or dark", "", `<div class="ui-actions">${MODES.map(([m, words]) => `<button type="button" class="ui-button set-choice" aria-pressed="${m === a.mode}" data-mode="${m}">${words}</button>`).join("")}</div>`)}
        ${palettes(a, "dark")}${editor(a, "dark")}
        ${palettes(a, "light")}${editor(a, "light")}
      </fieldset>
      ${file ? `<p class="set-foot">Saved in ${escapeHtml(file)}</p>` : ""}`;
    if (focused) view.querySelector<HTMLElement>(focused)?.focus();
  };

  // Saves run one after the other, so the last choice is the one that stays.
  let saving: Promise<void> = Promise.resolve();
  let saved = appearanceAtom.get().appearance;
  let latest = 0;
  const change = (part: Partial<Appearance>): void => {
    const data = appearanceAtom.get();
    const next = { ...data.appearance, ...part };
    const turn = ++latest;
    failure = "";
    appearanceAtom.set({ ...data, appearance: next });
    saving = saving.then(async () => {
      if (turn !== latest) return;
      try {
        const res = await api.saveAppearance(next);
        if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
        saved = next;
        // Only where it is kept: a newer choice may be on screen already.
        const { path, readOnly, error } = res.data;
        appearanceAtom.set({ ...appearanceAtom.get(), path, readOnly, error });
      } catch (e) {
        if (turn !== latest) return;
        failure = `Not saved: ${errorText(e)}`;
        appearanceAtom.set({ ...appearanceAtom.get(), appearance: saved });
      }
    });
  };

  const setColors = (b: Brightness, colors: string[]): void => change({ [customKey(b)]: changedSlots(colors) });
  const setSlot = (b: Brightness, index: number, color: string): void => {
    setColors(b, customColors(appearanceAtom.get().appearance, b).map((c, i) => (i === index ? color : c)));
  };

  view.addEventListener("click", async (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("button");
    if (!target) return;
    const { mode, palette, action, pick } = target.dataset;
    const b = target.dataset.brightness as Brightness;
    if (mode) change({ mode: mode as Mode });
    else if (palette) change({ [b]: palette });
    else if (pick) {
      picked[b] = Number(pick);
      render();
    } else if (action === "paste") {
      pasting = b;
      render();
      view.querySelector<HTMLElement>("#paste-scheme")?.focus();
    } else if (action === "paste-cancel") {
      pasting = null;
      render();
    } else if (action === "paste-apply" && pasting) {
      const read = parseBase16(view.querySelector<HTMLTextAreaElement>("#paste-scheme")!.value);
      if (!read.size) {
        view.querySelector("[data-slot='paste-error']")!.textContent = "No colors found. Each line looks like base00 = \"282a36\";";
        return;
      }
      const into = pasting;
      pasting = null;
      setColors(into, customColors(appearanceAtom.get().appearance, into).map((c, i) => read.get(i) ?? c));
    } else if (action === "reset") {
      if (await confirmDialog(`Reset the custom ${b} colors?`, "Your own colors are lost, unless you have them somewhere else.", "Reset")) setColors(b, [...DEFAULT_BASE16]);
    }
  });

  view.addEventListener("change", (event) => {
    const input = event.target as HTMLInputElement;
    const b = input.dataset.brightness as Brightness;
    if (input.dataset.slotColor) setSlot(b, Number(input.dataset.slotColor), input.value.toLowerCase());
    if (input.dataset.slotHex) {
      const color = parseHex(input.value);
      input.toggleAttribute("aria-invalid", !color);
      if (color) setSlot(b, Number(input.dataset.slotHex), color);
    }
  });

  const unsub = appearanceAtom.subscribe(render);
  return unsub;
}

/** Finds the same control again after a redraw. */
function focusKey(e: HTMLElement): string | null {
  const keys = ["mode", "palette", "action", "pick", "slotColor", "slotHex", "brightness"];
  const parts = keys.filter((k) => e.dataset[k]).map((k) => `[data-${k.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}='${CSS.escape(e.dataset[k]!)}']`);
  return parts.length ? parts.join("") : null;
}
