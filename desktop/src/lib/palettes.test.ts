import { describe, expect, it } from "vitest";
import { contrast, DARK_PALETTES, DEFAULT_BASE16, LIGHT_PALETTES, mix, parseBase16, parseHex, paletteFromBase16, readable } from "./palettes";
import { paletteAtom, paletteVariables } from "./theme";

const custom = paletteFromBase16(DEFAULT_BASE16, "dark");

describe("palettes", () => {
  it("starts with the phone's custom Dracula", () => {
    expect(paletteAtom.get()).toEqual(custom);
    expect(custom).toMatchObject({ bg: "#000000", surface: "#333547", accent: "#d95bff", muted: "#62d6e8", danger: "#ea51b2" });
  });

  it("lists each brightness apart, with unique ids", () => {
    for (const [list, brightness] of [[DARK_PALETTES, "dark"], [LIGHT_PALETTES, "light"]] as const) {
      expect(new Set(list.map((p) => p.id)).size).toBe(list.length);
      expect(list.every((p) => p.brightness === brightness)).toBe(true);
    }
    expect(LIGHT_PALETTES[0].name).toBe("Alucard");
  });

  it.each([...DARK_PALETTES, ...LIGHT_PALETTES, custom, paletteFromBase16(DEFAULT_BASE16, "light")].map((p) => [`${p.name} ${p.brightness}`, p] as const))(
    "%s keeps every text color readable",
    (_, p) => {
      const v = paletteVariables(p);
      for (const name of ["fg", "muted", "accent-text", "success-text", "warning-text", "danger-text"]) {
        for (const surface of [p.bg, v["--p-surface"], v["--p-surface2"]]) expect(contrast(v[`--p-${name}`], surface), name).toBeGreaterThanOrEqual(4.5);
      }
      expect(contrast(p.onAccent, p.accent)).toBeGreaterThanOrEqual(3);
    },
  );

  it("turns a base16 scheme around for light mode", () => {
    expect(paletteFromBase16(DEFAULT_BASE16, "light")).toMatchObject({ bg: "#f1f2f8", surface: "#f8f8f2", fg: "#000000" });
  });
});

describe("calm colors", () => {
  it("keep the bright second color of the custom Dracula for data", () => {
    const v = paletteVariables(custom);
    expect(v["--p-data-2"]).toBe("#62d6e8");
    expect(v["--p-muted"]).toBe("#a9aaae");
    expect(contrast(v["--p-surface"], "#000000")).toBeLessThan(1.25);
  });
  it.each([...DARK_PALETTES, ...LIGHT_PALETTES].map((p) => [`${p.name} ${p.brightness}`, p] as const))("%s: panels, controls and lines can be told apart", (_, p) => {
    const v = paletteVariables(p);
    const steps = [v["--p-bg"], v["--p-surface"], v["--p-surface2"], v["--p-hairline"]];
    expect(new Set(steps).size).toBe(4);
  });
});

describe("readable", () => {
  it("leaves a color that is already readable alone", () => {
    expect(readable("#62d6e8", "#f8f8f2", ["#000000", "#333547"])).toBe("#62d6e8");
  });
  it("falls back to the text color", () => {
    expect(readable("#333333", "#ffffff", ["#808080"])).toBe("#ffffff");
  });
});

describe("parsing", () => {
  it("reads base16 as Nix, YAML or plain text", () => {
    const read = parseBase16(`base00 = "282A36";\nbase0A: '#ignored'\nbase0B: '#50fa7b'\nBASE0F=00f769`);
    expect([...read]).toEqual([[0, "#282a36"], [11, "#50fa7b"], [15, "#00f769"]]);
  });
  it("accepts only six hex digits", () => {
    expect(parseHex(" #FFaa00 ")).toBe("#ffaa00");
    expect(parseHex("fa0")).toBeNull();
  });
  it("mixes halfway", () => expect(mix("#000000", "#ffffff", 0.5)).toBe("#808080"));
});
