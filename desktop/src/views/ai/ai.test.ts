import { describe, expect, it } from "vitest";
import { modelsWords, readLimit, usedWords } from "./cloudCalls";

describe("cloud limits", () => {
  it("reads calls a day, empty being no limit", () => {
    expect(readLimit(" 20 ")).toBe(20);
    expect(readLimit("0")).toBe(0);
    expect(readLimit("")).toBeNull();
    for (const bad of ["-1", "2.5", "lots"]) expect(readLimit(bad)).toEqual({ error: "Calls a day are a whole number, or empty for no limit" });
  });
  it("says what was used against each limit", () => {
    expect(usedWords(3, 20)).toBe("3 of 20");
    expect(usedWords(3, null)).toBe("3, no limit");
    const service = { service: "openrouter.ai", used: 4, limit: 20, set: false, models: [{ id: "free", used: 3, limit: 5 }, { id: "big", used: 1, limit: null }] };
    expect(modelsWords(service)).toBe("free 3 of 5, big 1");
  });
});
