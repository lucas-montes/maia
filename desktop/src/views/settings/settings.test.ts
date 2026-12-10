import { describe, expect, it } from "vitest";
import { customColors } from "../../lib/appearance";
import { DEFAULT_BASE16 } from "../../lib/palettes";
import { changedSlots } from "./appearance";
import { mailSummary } from "./mailAccounts";
import { providerLabel } from "./providers";
import type { Data } from "./rows";
import type { ModelStatus } from "../../lib/api";
import { brokenModels, healthWords } from "./sections";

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

describe("mailSummary", () => {
  const account = (address: string, status: "connected" | "reconnect") => ({ id: address, provider: "google" as const, address, status, lastSyncAt: null, lastError: null });
  it("puts an account that needs the user first", () => {
    expect(mailSummary([])).toBe("None connected");
    expect(mailSummary([account("a@x.com", "connected")])).toBe("a@x.com");
    expect(mailSummary([account("a@x.com", "connected"), account("b@x.com", "reconnect")])).toBe("1 account has to be connected again");
  });
});

describe("brokenModels", () => {
  const data = (keys: Record<string, boolean>, receiptOcr: string[]): Data =>
    ({
      settings: {
        effective: {
          models: {
            flash: { provider: "gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta", model: "m" },
            local: { provider: "openai", baseUrl: "http://localhost:11434/v1", model: "m" },
          },
          tasks: { receiptOcr },
        },
        secrets: { models: keys },
      },
      sync: null,
      mail: null,
    }) as unknown as Data;
  it("needs a key only where one is used and the service asks for it", () => {
    expect(brokenModels(data({}, []))).toEqual([]);
    expect(brokenModels(data({}, ["flash", "local"]))).toEqual(["flash"]);
    expect(brokenModels(data({ flash: true }, ["flash", "local"]))).toEqual([]);
  });
  it("finds one that is not declared", () => expect(brokenModels(data({}, ["gone"]))).toEqual(["gone"]));
});

describe("model health", () => {
  const status = (over: Partial<ModelStatus>): ModelStatus => ({
    modelId: "local",
    model: "qwen",
    tasks: ["receiptOcr"],
    state: "ok",
    available: true,
    failure: null,
    lastError: null,
    consecutive: 0,
    coolingUntil: null,
    updatedAt: 0,
    inFlight: 0,
    maxConcurrent: 1,
    requestsPerMinute: null,
    ...over,
  });

  it("says whether a model is ready, busy, resting or off", () => {
    expect(healthWords(status({}))).toMatchObject({ words: "Ready", state: "done", hint: "0 of 1 call at once" });
    expect(healthWords(status({ inFlight: 2, maxConcurrent: 4, requestsPerMinute: 10 })).words).toBe("Reading, 2 of 4 calls at once, at most 10 a minute");
    const resting = healthWords(status({ state: "cooling", available: false, coolingUntil: 1_000, failure: "timeout", lastError: "timed out" }));
    expect(resting.state).toBe("waiting");
    expect(resting.words).toMatch(/^Resting until .+: asked only when no other model answers$/);
    expect(resting.hint).toBe("timeout: timed out");
    expect(healthWords(status({ state: "disabled", available: false, failure: "api_error", lastError: "401: bad key" })).state).toBe("failed");
  });
});
