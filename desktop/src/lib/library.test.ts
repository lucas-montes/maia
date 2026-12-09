import { describe, expect, it } from "vitest";
import { clipLength, linkHost, linkSource, shortWhen, tagCss, tagWords } from "./library";

describe("library", () => {
  it("turns stored ARGB into CSS", () => {
    expect(tagCss(0xff8be9fd)).toBe("#8be9fd");
    expect(tagCss(-7607811)).toBe("#8be9fd");
    expect(tagCss(null)).toBeNull();
  });

  it("says when, shortly", () => {
    const now = new Date(2026, 11, 9, 15, 0);
    expect(shortWhen(new Date(2026, 11, 9, 9, 12).getTime(), now)).toMatch(/^Today, /);
    expect(shortWhen(new Date(2026, 11, 8, 23, 0).getTime(), now)).toBe("Yesterday");
    expect(shortWhen(new Date(2026, 10, 2).getTime(), now)).not.toMatch(/2026/);
    expect(shortWhen(new Date(2025, 10, 2).getTime(), now)).toMatch(/2025/);
  });

  it("names clips, sources, hosts and tag words", () => {
    expect(clipLength(42_400)).toBe("0:42");
    expect(clipLength(725_000)).toBe("12:05");
    expect(linkSource("chrome-extension")).toBe("Chrome");
    expect(linkSource(null)).toBe("By hand");
    expect(linkHost("https://www.sqlite.org/qp.html")).toBe("sqlite.org");
    expect(linkHost("not a url")).toBe("not a url");
    expect(tagWords(" dev, article,,dev ")).toEqual(["dev", "article"]);
  });
});
