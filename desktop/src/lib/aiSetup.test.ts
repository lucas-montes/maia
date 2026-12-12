import { describe, expect, it } from "vitest";
import { choices, documentOf, failedShare, figureWords, kindWords, moved, routeWords, seconds, taskLabel, type AiModel } from "./aiSetup";

const model = (id: string, over: Partial<AiModel> = {}): AiModel => ({
  id,
  provider: "openai",
  model: id,
  baseUrl: null,
  vision: true,
  maxConcurrent: null,
  requestsPerMinute: null,
  enabled: true,
  origin: "user",
  keySet: true,
  tasks: [],
  figures: { calls: 0, ok: 0, withFailedChecks: 0, cleaned: 0, averageMs: null },
  ...over,
});

describe("routes", () => {
  it("are written as their steps", () => {
    expect(routeWords({ modelId: "gemma", ocrModelId: null, withPicture: true })).toBe("gemma");
    expect(routeWords({ modelId: "gemma", ocrModelId: "glm-ocr", withPicture: false })).toBe("glm-ocr → gemma");
  });
  it("offer enabled models, only those reading pictures where a picture goes, and keep the one chosen", () => {
    const models = [model("eye"), model("text", { vision: false }), model("off", { enabled: false })];
    expect(choices(models, true).map((m) => m.id)).toEqual(["eye"]);
    expect(choices(models, false).map((m) => m.id)).toEqual(["eye", "text"]);
    expect(choices(models, true, "off").map((m) => m.id)).toEqual(["eye", "off"]);
  });
  it("move one place, never past either end", () => {
    expect(moved(["a", "b", "c"], 2, -1)).toEqual(["a", "c", "b"]);
    expect(moved(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
    expect(moved(["a", "b"], 0, -1)).toEqual(["a", "b"]);
  });
});

describe("figures", () => {
  it("say how usable a model's readings were", () => {
    expect(figureWords(undefined).words).toBe("No readings yet");
    expect(figureWords({ calls: 397, ok: 0, withFailedChecks: 0, cleaned: 0, averageMs: null })).toEqual({ words: "397 calls, none usable", state: "failed" });
    expect(figureWords({ calls: 390, ok: 156, withFailedChecks: 108, cleaned: 90, averageMs: 51_000 })).toEqual({ words: "156 of 390 usable, checks failed on 69%", state: "waiting" });
    expect(figureWords({ calls: 70, ok: 60, withFailedChecks: 0, cleaned: 0, averageMs: 25_000 }).words).toBe("60 of 70 usable, checks all passed");
    expect(failedShare({ calls: 1, ok: 0, withFailedChecks: 0, cleaned: 0, averageMs: null })).toBe("–");
  });
  it("time in seconds", () => {
    expect(seconds(null)).toBe("–");
    expect(seconds(2_340)).toBe("2.3 s");
    expect(seconds(51_400)).toBe("51 s");
  });
});

describe("the error log", () => {
  it("names tasks by pipeline key or API name", () => {
    expect(taskLabel("receipt_ocr_better")).toBe("Read receipts again");
    expect(taskLabel("statementExtraction")).toBe("Read statements");
    expect(taskLabel("other")).toBe("other");
  });
  it("says each kind in words", () => {
    expect(kindWords("check").words).toBe("Check failed");
    expect(kindWords("cleaned").words).toBe("Value fixed");
    expect(kindWords("quota_exhausted")).toEqual({ words: "Call failed: quota exhausted", state: "failed" });
  });
  it("links a receipt and names a statement", () => {
    expect(documentOf("receipt:01J")).toEqual({ receipt: "01J" });
    expect(documentOf("statement:/data/statements/firstrade-2026-11.pdf")).toEqual({ text: "firstrade-2026-11.pdf" });
    expect(documentOf(null)).toBeNull();
  });
});
