import { describe, expect, test } from "vitest";
import type { ModelStatus } from "./api";
import { idsHealth, restingWords } from "./modelChoice";

const now = Date.UTC(2026, 11, 11, 14, 0);
const model = (modelId: string, tasks: string[], over: Partial<ModelStatus> = {}): ModelStatus => ({
  modelId, model: modelId, tasks, state: "ok", available: true, failure: null, lastError: null, consecutive: 0, coolingUntil: null,
  updatedAt: 0, inFlight: 0, maxConcurrent: 1, requestsPerMinute: null, ...over,
});
const models = [
  model("ollama-gemma4", ["receiptOcr"]),
  model("gemini-flash", ["receiptOcr"], { state: "cooling", available: false, failure: "quota_exhausted", coolingUntil: now + 25 * 60_000 }),
  model("openrouter-gemma4", ["receiptOcr"]),
  model("openrouter-nemotron", ["statementExtraction"], { state: "disabled", available: false, failure: "api_error" }),
];

describe("which models can answer before the click", () => {
  test("ready and resting, with why and until when", () => {
    const h = idsHealth(models, models.filter((m) => m.tasks.includes("receiptOcr")).map((m) => m.modelId));
    expect(h.ready).toEqual(["ollama-gemma4", "openrouter-gemma4"]);
    expect(restingWords(h, now)).toBe("gemini-flash: quota used up, back in 25 min");
  });

  test("a strategy's models, each once; a refused key waits for a new one", () => {
    const h = idsHealth(models, ["openrouter-nemotron", "ollama-gemma4", "openrouter-nemotron", "gone"]);
    expect(h.ids).toEqual(["openrouter-nemotron", "ollama-gemma4"]);
    expect(restingWords(h, now)).toBe("openrouter-nemotron: key refused");
  });

  test("all ready says nothing", () => {
    expect(restingWords(idsHealth(models, ["ollama-gemma4"]), now)).toBe("");
  });
});
