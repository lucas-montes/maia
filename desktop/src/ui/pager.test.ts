import { describe, expect, it } from "vitest";
import { pageOf } from "./listState";
import { pagerHtml } from "./parts";

describe("pages", () => {
  const rows = Array.from({ length: 45 }, (_, i) => i);

  it("shows 20 rows at a time", () => {
    expect(pageOf(rows, 0)).toMatchObject({ page: 0, pages: 3, shown: rows.slice(0, 20) });
    expect(pageOf(rows, 2).shown).toEqual([40, 41, 42, 43, 44]);
  });

  it("keeps the page inside the pages there are", () => {
    expect(pageOf(rows, 9).page).toBe(2);
    expect(pageOf(rows, -1).page).toBe(0);
    expect(pageOf([], 3)).toMatchObject({ page: 0, pages: 1, shown: [] });
  });

  it("says where the rows are, and has no pager for one page", () => {
    const html = pagerHtml(1, 3, 45, 20);
    expect(html).toContain("21–40 of 45");
    expect(html).toContain("Page 2 of 3");
    expect(html).toContain(`data-page="0"`);
    expect(html).toContain(`data-page="2"`);
    expect(pagerHtml(0, 3, 45, 20)).toMatch(/<button[^>]*data-page="-1" disabled>Previous/);
    expect(pagerHtml(0, 1, 12, 20)).toBe("");
  });
});
