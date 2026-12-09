import { atom } from "nanostores";
import { contrast, DEFAULT_BASE16, paletteFromBase16, readable, SERIES_COLORS, type Palette } from "./palettes";

/** The palette on screen. Charts read it when they draw; everything else gets
 *  it through the CSS variables below. */
export const paletteAtom = atom<Palette>(paletteFromBase16(DEFAULT_BASE16, "dark"));

export interface Comfort {
  highContrast: boolean;
  reducedMotion: boolean;
}

/** The CSS variables a palette sets; `styles/tokens.css` builds on them. High
 *  contrast asks more of colored text and draws hairlines as full outlines. */
export function paletteVariables(p: Palette, highContrast = false): Record<string, string> {
  const surfaces = [p.bg, p.surface];
  const text = (color: string): string => readable(color, p.fg, surfaces, highContrast ? 7 : 4.5);
  const on = (color: string): string => (contrast(p.bg, color) >= contrast(p.fg, color) ? p.bg : p.fg);
  return {
    "--p-bg": p.bg,
    "--p-surface": p.surface,
    "--p-surface2": p.surface2,
    "--p-raise": p.raise,
    "--p-fg": p.fg,
    "--p-muted": text(p.muted),
    "--p-line": p.line,
    "--p-hairline": highContrast ? text(p.line) : p.surface2,
    "--p-accent": p.accent,
    "--p-on-accent": p.onAccent,
    "--p-accent-text": text(p.accent),
    "--p-success": p.success,
    "--p-on-success": on(p.success),
    "--p-success-text": text(p.success),
    "--p-warning": p.warning,
    "--p-on-warning": on(p.warning),
    "--p-warning-text": text(p.warning),
    "--p-danger": p.danger,
    "--p-on-danger": p.onDanger,
    "--p-danger-text": text(p.danger),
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
