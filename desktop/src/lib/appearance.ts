import { atom } from "nanostores";
import { listen } from "@tauri-apps/api/event";
import { CUSTOM_ID, DARK_PALETTES, DEFAULT_BASE16, LIGHT_PALETTES, paletteFromBase16, parseHex, type Brightness, type Palette } from "./palettes";
import { applyPalette } from "./theme";

export type Mode = "system" | "dark" | "light";

/** The user's choice, as `appearance.json` holds it. */
export interface Appearance {
  mode: Mode;
  /** Palette ids; "custom" is the user's own colors. */
  dark: string;
  light: string;
  /** `base00` to `base0F`, as hex; a missing one keeps its default. */
  customDark: Record<string, string>;
  customLight: Record<string, string>;
}

/** What the desktop portal says; null and false are "no preference". */
export interface SystemAppearance {
  colorScheme: Brightness | null;
  highContrast: boolean;
  reducedMotion: boolean;
}

export interface AppearanceData {
  appearance: Appearance;
  system: SystemAppearance;
  path: string;
  /** Managed outside the app (by Nix, say), so it cannot be saved from here. */
  readOnly: boolean;
  /** Why the file could not be read; `appearance` is then the default. */
  error: string | null;
}

const DEFAULTS: AppearanceData = {
  appearance: { mode: "system", dark: CUSTOM_ID, light: LIGHT_PALETTES[0].id, customDark: {}, customLight: {} },
  system: { colorScheme: null, highContrast: false, reducedMotion: false },
  path: "",
  readOnly: false,
  error: null,
};

export const appearanceAtom = atom<AppearanceData>(DEFAULTS);

export function slotName(index: number): string {
  return `base0${index.toString(16).toUpperCase()}`;
}

/** The 16 custom colors for `brightness`, defaults filled in. */
export function customColors(a: Appearance, brightness: Brightness): string[] {
  const saved = brightness === "dark" ? a.customDark : a.customLight;
  return DEFAULT_BASE16.map((color, i) => parseHex(saved[slotName(i)] ?? "") ?? color);
}

/** The palette chosen for `brightness`; an unknown id gives the default one. */
export function chosenPalette(a: Appearance, brightness: Brightness): Palette {
  const custom = paletteFromBase16(customColors(a, brightness), brightness);
  const [id, list] = brightness === "dark" ? [a.dark, DARK_PALETTES] : [a.light, LIGHT_PALETTES];
  if (id === CUSTOM_ID) return custom;
  return list.find((p) => p.id === id) ?? (brightness === "dark" ? custom : LIGHT_PALETTES[0]);
}

/** Dark unless the user, or the system they follow, asks for light. */
export function currentBrightness({ appearance, system }: AppearanceData): Brightness {
  return appearance.mode === "system" ? (system.colorScheme ?? "dark") : appearance.mode;
}

/** Puts the saved colors on screen and keeps following the system. */
export function initAppearance(): void {
  const atStart = (window as { __MAIA_APPEARANCE__?: AppearanceData }).__MAIA_APPEARANCE__;
  if (atStart) appearanceAtom.set(atStart);
  appearanceAtom.subscribe((data) => {
    applyPalette(chosenPalette(data.appearance, currentBrightness(data)), data.system);
  });
  listen<SystemAppearance>("appearance-system", ({ payload }) => {
    appearanceAtom.set({ ...appearanceAtom.get(), system: payload });
  }).catch((e) => console.error("not following the system's appearance:", e));
}
