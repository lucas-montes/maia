import { atom } from "nanostores";
import { contrast, DEFAULT_BASE16, mix, paletteFromBase16, readable, SERIES_COLORS, stepTowards, type Palette } from "./palettes";

/** The palette on screen. Charts read it when they draw; everything else gets
 *  it through the CSS variables below. */
export const paletteAtom = atom<Palette>(paletteFromBase16(DEFAULT_BASE16, "dark"));

export interface Comfort {
  highContrast: boolean;
  reducedMotion: boolean;
}

/** The colors the app draws with. A palette is made for a small screen or a
 *  terminal; across a whole window its surfaces and secondary text are loud. So
 *  panels, controls and quiet text are stepped down from it, and its bright
 *  colors are left for data and for what needs the user. */
export interface UiColors {
  panel: string;
  /** Buttons, fields on a panel, the selected row. */
  control: string;
  hairline: string;
  /** Secondary text. */
  quiet: string;
  /** To tell things apart in charts and bars, the accent first. */
  data: string[];
}

function isVivid(hex: string): boolean {
  const n = parseInt(hex.slice(1), 16);
  const rgb = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  return Math.max(...rgb) - Math.min(...rgb) > 90;
}

export function uiColors(p: Palette, highContrast = false): UiColors {
  const panel = highContrast ? p.surface : stepTowards(p.bg, p.surface, p.bg, 1.17);
  const control = highContrast ? p.surface2 : stepTowards(panel, p.surface2, panel, 1.17);
  const surfaces = [p.bg, panel, control];
  const ratio = highContrast ? 7 : 4.5;
  // Many schemes keep a second bright color for secondary text: it is worth more
  // as data. The rest get the blue the phone uses for carbs.
  const second = isVivid(p.muted) ? p.muted : p.brightness === "dark" ? "#5e9fe0" : "#2e6fbf";
  return {
    panel,
    control,
    hairline: highContrast ? readable(p.line, p.fg, surfaces, ratio) : stepTowards(panel, p.line, panel, 1.3),
    quiet: readable(mix(p.fg, p.surface, 0.4), p.fg, surfaces, ratio),
    data: [p.accent, second, p.warning, p.success, p.danger],
  };
}

/** The CSS variables a palette sets; `styles/tokens.css` builds on them. */
export function paletteVariables(p: Palette, highContrast = false): Record<string, string> {
  const ui = uiColors(p, highContrast);
  const surfaces = [p.bg, ui.panel, ui.control];
  const text = (color: string): string => readable(color, p.fg, surfaces, highContrast ? 7 : 4.5);
  const on = (color: string): string => (contrast(p.bg, color) >= contrast(p.fg, color) ? p.bg : p.fg);
  return {
    "--p-bg": p.bg,
    "--p-surface": ui.panel,
    "--p-surface2": ui.control,
    "--p-raise": ui.control,
    "--p-fg": p.fg,
    "--p-muted": ui.quiet,
    "--p-line": p.line,
    "--p-hairline": ui.hairline,
    "--p-accent": p.accent,
    "--p-on-accent": p.onAccent,
    "--p-accent-text": text(p.accent),
    "--p-accent-soft": mix(ui.panel, p.accent, 0.2),
    "--p-success": p.success,
    "--p-on-success": on(p.success),
    "--p-success-text": text(p.success),
    "--p-warning": p.warning,
    "--p-on-warning": on(p.warning),
    "--p-warning-text": text(p.warning),
    "--p-danger": p.danger,
    "--p-on-danger": p.onDanger,
    "--p-danger-text": text(p.danger),
    ...Object.fromEntries(ui.data.map((color, i) => [`--p-data-${i + 1}`, color])),
    ...Object.fromEntries(SERIES_COLORS[p.brightness].map((color, i) => [`--p-series-${i + 1}`, color])),
  };
}

/** Puts `p` on screen at once, without touching what a view is showing. */
export function applyPalette(p: Palette, comfort: Comfort): void {
  const style = document.documentElement.style;
  document.documentElement.toggleAttribute("data-reduced-motion", comfort.reducedMotion);
  for (const [name, value] of Object.entries(paletteVariables(p, comfort.highContrast))) style.setProperty(name, value);
  style.colorScheme = p.brightness;
  paletteAtom.set(p);
}
