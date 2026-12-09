import { describe, expect, it } from "vitest";
import { appearanceAtom, chosenPalette, currentBrightness, customColors, type Appearance } from "./appearance";
import { contrast, DARK_PALETTES, DEFAULT_BASE16, LIGHT_PALETTES } from "./palettes";
import { paletteVariables } from "./theme";

const start = appearanceAtom.get();
const choice = (change: Partial<Appearance>): Appearance => ({ ...start.appearance, ...change });

describe("chosenPalette", () => {
  it("defaults to the custom Dracula and Alucard", () => {
    expect(chosenPalette(start.appearance, "dark")).toMatchObject({ id: "custom", bg: "#000000", accent: "#d95bff" });
    expect(chosenPalette(start.appearance, "light").id).toBe("alucard");
  });

  it("finds a palette by id, per brightness", () => {
    const a = choice({ dark: "teal", light: "teal" });
    expect(chosenPalette(a, "dark")).toBe(DARK_PALETTES.find((p) => p.id === "teal"));
    expect(chosenPalette(a, "light")).toBe(LIGHT_PALETTES.find((p) => p.id === "teal"));
  });

  it("falls back to the default for an id it does not know", () => {
    const a = choice({ dark: "gone", light: "gone" });
    expect([chosenPalette(a, "dark").id, chosenPalette(a, "light").id]).toEqual(["custom", "alucard"]);
  });

  it("fills in custom colors that are missing or wrong", () => {
    const colors = customColors(choice({ customDark: { base00: "101010", base09: "nope" } }), "dark");
    expect(colors[0]).toBe("#101010");
    expect(colors.slice(1)).toEqual(DEFAULT_BASE16.slice(1));
  });
});

describe("currentBrightness", () => {
  const at = (mode: Appearance["mode"], colorScheme: "dark" | "light" | null) =>
    currentBrightness({ ...start, appearance: choice({ mode }), system: { ...start.system, colorScheme } });
  it("follows the system, and is dark without a preference", () => {
    expect([at("system", "light"), at("system", "dark"), at("system", null)]).toEqual(["light", "dark", "dark"]);
  });
  it("lets the user's choice win", () => {
    expect([at("dark", "light"), at("light", "dark")]).toEqual(["dark", "light"]);
  });
});

it("asks for 7:1 text in high contrast", () => {
  for (const p of [...DARK_PALETTES, ...LIGHT_PALETTES]) {
    const reachable = Math.min(7, contrast(p.fg, p.bg), contrast(p.fg, p.surface));
    const v = paletteVariables(p, true);
    for (const surface of [p.bg, p.surface]) expect(contrast(v["--p-danger-text"], surface)).toBeGreaterThanOrEqual(reachable);
  }
});
