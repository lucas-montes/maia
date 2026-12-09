import { describe, expect, it } from "vitest";
import { customColors } from "../../lib/appearance";
import { DEFAULT_BASE16 } from "../../lib/palettes";
import { changedSlots } from "./appearance";
import { providerLabel } from "./providers";

describe("changedSlots", () => {
  it("keeps only what differs from the default, and reads back the same", () => {
    const colors = DEFAULT_BASE16.map((c, i) => (i === 0 ? "#101010" : i === 15 ? "#00ff00" : c));
    const saved = changedSlots(colors);
    expect(saved).toEqual({ base00: "101010", base0F: "00ff00" });
    expect(customColors({ mode: "dark", dark: "custom", light: "alucard", customDark: saved, customLight: {} }, "dark")).toEqual(colors);
  });
  it("is empty for the default colors", () => expect(changedSlots(DEFAULT_BASE16)).toEqual({}));
});

describe("providerLabel", () => {
  it.each([
    ["gemini", "https://generativelanguage.googleapis.com/v1beta/models/", "Gemini"],
    ["openai", "https://openrouter.ai/api/v1/chat/completions", "OpenRouter"],
    ["openai", "http://127.0.0.1:11434/v1", "Ollama (local)"],
    ["openai", "http://10.0.0.5:8000/v1", "OpenAI-compatible"],
    ["gemini", "https://proxy.example/v1", "Gemini (custom URL)"],
  ] as const)("%s at %s is %s", (provider, baseUrl, label) => {
    expect(providerLabel({ provider, baseUrl, model: "m" })).toBe(label);
  });
});
