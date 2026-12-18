import { describe, expect, it } from "vitest";
import { customColors } from "../../lib/appearance";
import { DEFAULT_BASE16 } from "../../lib/palettes";
import { changedSlots } from "./appearance";
import { mailSummary } from "./mailAccounts";
import { providerLabel } from "./providers";
import type { AiModel } from "../../lib/aiSetup";
import type { ModelStatus } from "../../lib/api";
import { brokenModels, healthWords, modelsStatus, needsKey } from "../ai/models";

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

describe("models that cannot be used", () => {
  const model = (over: Partial<AiModel>): AiModel => ({
    id: "flash",
    provider: "gemini",
    model: "gemini-flash",
    baseUrl: null,
    vision: true,
    maxConcurrent: null,
    requestsPerMinute: null,
    enabled: true,
    origin: "nix",
    keySet: false,
    tasks: ["receiptOcr"],
    figures: { calls: 0, ok: 0, withFailedChecks: 0, cleaned: 0, averageMs: null },
    ...over,
  });
  const local = model({ id: "local", provider: "openai", baseUrl: "http://localhost:11434/v1", model: "gemma4:e2b" });

  it("needs a key only from a service that asks for one", () => {
    expect(needsKey(model({}))).toBe(true);
    expect(needsKey(local)).toBe(false);
    expect(needsKey(model({ provider: "openai", baseUrl: null }))).toBe(true);
  });
  it("counts a model in a pipeline that is off or has no key it needs", () => {
    expect(brokenModels([model({}), local]).map((m) => m.id)).toEqual(["flash"]);
    expect(brokenModels([model({ keySet: true }), model({ id: "spare", tasks: [] })])).toEqual([]);
    expect(brokenModels([{ ...local, enabled: false }]).map((m) => m.id)).toEqual(["local"]);
  });
  it("says so in the list, before resting models and the count", () => {
    const ai = { models: [model({}), local], secretsFile: "/s", retentionDays: 30 };
    expect(modelsStatus(ai, null)).toEqual({ words: "flash cannot be used", state: "waiting" });
    expect(modelsStatus({ ...ai, models: [local] }, null)).toEqual({ words: "1 model" });
    expect(modelsStatus(undefined, null)).toEqual({ words: "" });
  });
});
