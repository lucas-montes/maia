import { describe, expect, test } from "vitest";
import type { ModelStatus } from "./api";
import { readButtonState, readingModels, taskHealth } from "./modelChoice";

const now = Date.UTC(2026, 11, 11, 14, 0);
const model = (modelId: string, tasks: string[], over: Partial<ModelStatus> = {}): ModelStatus => ({
  modelId, model: modelId, tasks, state: "ok", available: true, failure: null, lastError: null, consecutive: 0, coolingUntil: null,
  updatedAt: 0, inFlight: 0, maxConcurrent: 1, requestsPerMinute: null, ...over,
});
const models = [
  model("ollama-gemma4", ["receiptOcr"]),
  model("gemini-flash", ["receiptOcrBetter"], { state: "cooling", available: false, failure: "quota_exhausted", coolingUntil: now + 25 * 60_000 }),
  model("openrouter-gemma4", ["receiptOcrBetter"]),
  model("openrouter-nemotron", ["receiptOcrBetter"], { state: "disabled", available: false, failure: "api_error" }),
];

describe("which models can answer before the click", () => {
  test("ready and resting, with why and until when", () => {
    const h = taskHealth(models, "receiptOcrBetter");
    expect(h.ready).toEqual(["openrouter-gemma4"]);
    expect(readButtonState(h, now)).toEqual({ usable: true, note: "1 of 3 ready; gemini-flash: quota used up, back in 25 min; openrouter-nemotron: key refused" });
  });

  test("none can answer: the button says so and is off", () => {
    const h = taskHealth(models.filter((m) => m.modelId !== "openrouter-gemma4"), "receiptOcrBetter");
    expect(readButtonState(h, now)).toMatchObject({ usable: false, note: expect.stringMatching(/^none can answer now: gemini-flash/) });
  });

  test("all ready, or none set up", () => {
    expect(readButtonState(taskHealth(models, "receiptOcr"), now)).toEqual({ usable: true, note: "" });
    expect(readButtonState(taskHealth(models, "statementExtraction"), now)).toEqual({ usable: false, note: "none set up" });
    expect(readButtonState(null)).toEqual({ usable: false, note: "none set up" });
  });
});

describe("choosing one model to read with", () => {
  test("local first, each once, resting ones say why", () => {
    const both = [...models, model("shared", ["receiptOcr", "receiptOcrBetter"])];
    const picks = readingModels({ local: taskHealth(both, "receiptOcr"), better: taskHealth(both, "receiptOcrBetter") }, now);
    expect(picks.map((p) => `${p.group}:${p.id}`)).toEqual(["local:ollama-gemma4", "local:shared", "better:gemini-flash", "better:openrouter-gemma4", "better:openrouter-nemotron"]);
    expect(picks.find((p) => p.id === "gemini-flash")).toMatchObject({ ready: false, note: "quota used up, back in 25 min" });
    expect(picks.find((p) => p.id === "openrouter-nemotron")).toMatchObject({ ready: false, note: "key refused" });
    expect(picks[0]).toMatchObject({ ready: true, note: "ready" });
  });
});
