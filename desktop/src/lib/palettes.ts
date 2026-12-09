/** The color palettes, the same as the phone's
 *  (`mobile/lib/src/ui/palettes.dart`): keep the two in step. */

export type Brightness = "dark" | "light";

/** The 13 roles every page draws from, as `#rrggbb`. */
export interface PaletteColors {
  /** Page canvas. */
  bg: string;
  /** Cards, grouped sections and form fields. */
  surface: string;
  /** Highest surface: buttons, selected rows, hairlines. */
  surface2: string;
  /** Dialogs and menus. */
  raise: string;
  fg: string;
  /** Secondary text and icons. */
  muted: string;
  /** Strong outlines. */
  line: string;
  accent: string;
  onAccent: string;
  success: string;
  warning: string;
  danger: string;
  onDanger: string;
}

export interface Palette extends PaletteColors {
  id: string;
  name: string;
  brightness: Brightness;
}

export const DARK_PALETTES: Palette[] = [
  {
    id: "dracula",
    name: "Dracula",
    brightness: "dark",
    bg: "#282a36",
    surface: "#313343",
    surface2: "#44475a",
    raise: "#363949",
    fg: "#f8f8f2",
    muted: "#a9b0d3",
    line: "#44475a",
    accent: "#bd93f9",
    onAccent: "#282a36",
    success: "#50fa7b",
    warning: "#ffb86c",
    danger: "#ff5555",
    onDanger: "#282a36",
  },
  {
    id: "mocha",
    name: "Catppuccin Mocha",
    brightness: "dark",
    bg: "#1e1e2e",
    surface: "#28283a",
    surface2: "#313244",
    raise: "#313244",
    fg: "#cdd6f4",
    muted: "#a6adc8",
    line: "#45475a",
    accent: "#cba6f7",
    onAccent: "#1e1e2e",
    success: "#a6e3a1",
    warning: "#fab387",
    danger: "#f38ba8",
    onDanger: "#1e1e2e",
  },
  {
    id: "nord",
    name: "Nord",
    brightness: "dark",
    bg: "#2e3440",
    surface: "#3b4252",
    surface2: "#434c5e",
    raise: "#3b4252",
    fg: "#eceff4",
    muted: "#c2cad8",
    line: "#4c566a",
    accent: "#88c0d0",
    onAccent: "#2e3440",
    success: "#a3be8c",
    warning: "#ebcb8b",
    danger: "#d27983",
    onDanger: "#2e3440",
  },
  {
    id: "gruvbox",
    name: "Gruvbox Dark",
    brightness: "dark",
    bg: "#282828",
    surface: "#32302f",
    surface2: "#3c3836",
    raise: "#3c3836",
    fg: "#ebdbb2",
    muted: "#bdae93",
    line: "#504945",
    accent: "#fabd2f",
    onAccent: "#282828",
    success: "#b8bb26",
    warning: "#fe8019",
    danger: "#fb4934",
    onDanger: "#282828",
  },
  {
    id: "solarized",
    name: "Solarized Dark",
    brightness: "dark",
    bg: "#002b36",
    surface: "#073642",
    surface2: "#0d4251",
    raise: "#073642",
    fg: "#eee8d5",
    muted: "#93a1a1",
    line: "#16505f",
    accent: "#268bd2",
    onAccent: "#fdf6e3",
    success: "#859900",
    warning: "#b58900",
    danger: "#e2504b",
    onDanger: "#fdf6e3",
  },
  {
    id: "tokyo",
    name: "Tokyo Night",
    brightness: "dark",
    bg: "#1a1b26",
    surface: "#222436",
    surface2: "#292e42",
    raise: "#24283b",
    fg: "#c0caf5",
    muted: "#a9b1d6",
    line: "#3b4261",
    accent: "#7aa2f7",
    onAccent: "#1a1b26",
    success: "#9ece6a",
    warning: "#e0af68",
    danger: "#f7768e",
    onDanger: "#1a1b26",
  },
  {
    id: "teal",
    name: "Maia Teal",
    brightness: "dark",
    bg: "#101415",
    surface: "#181d1e",
    surface2: "#333b3c",
    raise: "#282f30",
    fg: "#dee4e2",
    muted: "#bec9c6",
    line: "#3f4947",
    accent: "#80d5ce",
    onAccent: "#003734",
    success: "#81c784",
    warning: "#ffb74d",
    danger: "#ffb4ab",
    onDanger: "#690005",
  },
];

export const LIGHT_PALETTES: Palette[] = [
  {
    id: "alucard",
    name: "Alucard",
    brightness: "light",
    bg: "#fffbeb",
    surface: "#f6f1dc",
    surface2: "#ece6cf",
    raise: "#fffdf5",
    fg: "#1f1f1f",
    muted: "#635d45",
    line: "#dcd6c0",
    accent: "#644ac9",
    onAccent: "#ffffff",
    success: "#14710a",
    warning: "#a34d14",
    danger: "#cb3a2a",
    onDanger: "#ffffff",
  },
  {
    id: "latte",
    name: "Catppuccin Latte",
    brightness: "light",
    bg: "#eff1f5",
    surface: "#e6e9ef",
    surface2: "#dce0e8",
    raise: "#f8f9fb",
    fg: "#4c4f69",
    muted: "#5c5f77",
    line: "#ccd0da",
    accent: "#8839ef",
    onAccent: "#ffffff",
    success: "#2f7d1f",
    warning: "#b4530a",
    danger: "#d20f39",
    onDanger: "#ffffff",
  },
  {
    id: "nordlight",
    name: "Nord Light",
    brightness: "light",
    bg: "#eceff4",
    surface: "#e5e9f0",
    surface2: "#d8dee9",
    raise: "#f5f7fa",
    fg: "#2e3440",
    muted: "#4c566a",
    line: "#cdd4e0",
    accent: "#5e81ac",
    onAccent: "#ffffff",
    success: "#4e7a38",
    warning: "#966a10",
    danger: "#b0464f",
    onDanger: "#ffffff",
  },
  {
    id: "gruvlight",
    name: "Gruvbox Light",
    brightness: "light",
    bg: "#fbf1c7",
    surface: "#f2e5bc",
    surface2: "#ebdbb2",
    raise: "#f9f5d7",
    fg: "#3c3836",
    muted: "#665c54",
    line: "#d5c4a1",
    accent: "#af3a03",
    onAccent: "#fbf1c7",
    success: "#79740e",
    warning: "#b57614",
    danger: "#9d0006",
    onDanger: "#fbf1c7",
  },
  {
    id: "sollight",
    name: "Solarized Light",
    brightness: "light",
    bg: "#fdf6e3",
    surface: "#eee8d5",
    surface2: "#e4ddc8",
    raise: "#fffbf0",
    fg: "#073642",
    muted: "#586e75",
    line: "#ddd6c1",
    accent: "#1f78b8",
    onAccent: "#ffffff",
    success: "#647300",
    warning: "#8c6800",
    danger: "#c42b28",
    onDanger: "#ffffff",
  },
  {
    id: "tokyoday",
    name: "Tokyo Day",
    brightness: "light",
    bg: "#e1e2e7",
    surface: "#d5d6db",
    surface2: "#c8cad3",
    raise: "#ecedf1",
    fg: "#343b58",
    muted: "#5a6191",
    line: "#c4c8da",
    accent: "#2e7de9",
    onAccent: "#ffffff",
    success: "#4f6e2e",
    warning: "#8c6c3e",
    danger: "#d21f55",
    onDanger: "#ffffff",
  },
  {
    id: "teal",
    name: "Maia Teal",
    brightness: "light",
    bg: "#f4fbf9",
    surface: "#eef5f3",
    surface2: "#dde4e2",
    raise: "#e9efed",
    fg: "#161d1c",
    muted: "#3f4947",
    line: "#bec9c6",
    accent: "#006a64",
    onAccent: "#ffffff",
    success: "#2e7d32",
    warning: "#8a4f00",
    danger: "#ba1a1a",
    onDanger: "#ffffff",
  },
];

/** The id of the user's own palette, one per brightness. */
export const CUSTOM_ID = "custom";

/** The custom palette's starting colors, base00 to base0F. */
export const DEFAULT_BASE16: readonly string[] = [
  "#000000", // base00
  "#333547", // base01
  "#44475a", // base02
  "#6272a4", // base03
  "#62d6e8", // base04
  "#f8f8f2", // base05
  "#f1f2f8", // base06
  "#f3f981", // base07
  "#ea51b2", // base08
  "#d95bff", // base09
  "#3ff0a9", // base0A
  "#ebff87", // base0B
  "#a1efe4", // base0C
  "#51d6f4", // base0D
  "#ff2fb3", // base0E
  "#00f769", // base0F
];

/** Hues for telling chart series apart, in a fixed order picked so neighbours
 *  stay distinct for color-blind readers. */
export const SERIES_COLORS: Record<Brightness, string[]> = {
  dark: ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"],
  light: ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"],
};

type Rgb = [number, number, number];

function toRgb(hex: string): Rgb {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** `a` moved towards `b` by `t` (0 to 1). */
export function mix(a: string, b: string, t: number): string {
  const [x, y] = [toRgb(a), toRgb(b)];
  return `#${x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, "0")).join("")}`;
}

export function withAlpha(hex: string, alpha: number): string {
  return `rgba(${toRgb(hex).join(", ")}, ${alpha})`;
}

function luminance(hex: string): number {
  const [r, g, b] = toRgb(hex).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG contrast ratio, 1 to 21. */
export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** `color` as text: moved towards `fg` only as far as it takes to reach `ratio`
 *  on every one of `surfaces`. Colors that already do are left alone. */
export function readable(color: string, fg: string, surfaces: string[], ratio = 4.5): string {
  for (let t = 0; t < 1; t += 0.05) {
    const candidate = mix(color, fg, t);
    if (surfaces.every((s) => contrast(candidate, s) >= ratio)) return candidate;
  }
  return fg;
}

/** `from` moved towards `to` only as far as it takes to stand out from
 *  `against` by `ratio`; all the way when that is not enough. */
export function stepTowards(from: string, to: string, against: string, ratio: number): string {
  for (let t = 0; t < 1; t += 0.05) {
    const candidate = mix(from, to, t);
    if (contrast(candidate, against) >= ratio) return candidate;
  }
  return to;
}

/** The 13 roles from 16 base16 colors. Dark reads the scheme as written
 *  (base00 darkest); light turns it around (base06 canvas, base00 text). */
export function paletteFromBase16(c: readonly string[], brightness: Brightness): Palette {
  const shared = {
    id: CUSTOM_ID,
    name: "Custom",
    brightness,
    accent: c[0x9],
    onAccent: c[0x0],
    success: c[0xf],
    warning: c[0xb],
    danger: c[0x8],
    onDanger: c[0x0],
  };
  return brightness === "dark"
    ? { ...shared, bg: c[0x0], surface: c[0x1], surface2: c[0x2], raise: mix(c[0x1], c[0x2], 0.5), fg: c[0x5], muted: c[0x4], line: c[0x3] }
    : {
        ...shared,
        bg: c[0x6],
        surface: c[0x5],
        surface2: mix(c[0x6], c[0x3], 0.2),
        raise: c[0x5],
        fg: c[0x0],
        muted: c[0x3],
        line: mix(c[0x6], c[0x3], 0.35),
      };
}

/** `#rrggbb` from "RRGGBB" or "#RRGGBB"; null when it isn't six hex digits. */
export function parseHex(text: string): string | null {
  const t = text.trim().replace(/^#/, "");
  return /^[0-9a-f]{6}$/i.test(t) ? `#${t.toLowerCase()}` : null;
}

/** Reads `baseXX = "rrggbb"` lines (Nix, YAML or plain) into slot → color. */
export function parseBase16(text: string): Map<number, string> {
  const out = new Map<number, string>();
  for (const m of text.matchAll(/base0([0-9a-f])\s*[:=]\s*["']?#?([0-9a-f]{6})/gi)) {
    out.set(parseInt(m[1], 16), `#${m[2].toLowerCase()}`);
  }
  return out;
}
