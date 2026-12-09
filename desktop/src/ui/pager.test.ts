import { describe, expect, it } from "vitest";
import { pageNumbers, pageOf } from "./listState";
import { pagerHtml, pagerTopHtml } from "./pager";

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
    expect(pagerHtml(0, 3, 45, 20)).toMatch(/data-page="-1" data-step="prev" disabled>Previous/);
    expect(pagerHtml(0, 1, 12, 20)).toBe("");
  });

  it("numbers the ends, two pages on each side and the gaps", () => {
    expect(pageNumbers(0, 3)).toEqual([0, 1, 2]);
    expect(pageNumbers(6, 14)).toEqual([0, null, 4, 5, 6, 7, 8, null, 13]);
    // A gap of one page is that page.
    expect(pageNumbers(3, 10)).toEqual([0, 1, 2, 3, 4, 5, null, 9]);
    const html = pagerHtml(6, 14, 280, 20);
    expect(html).toContain(`aria-current="page" aria-label="Page 7">7</button>`);
    expect(html.match(/ui-pager-gap/g)).toHaveLength(2);
  });

  it("offers a page box once there are many pages", () => {
    expect(pagerHtml(6, 14, 280, 20)).toContain(`data-page-jump value="7" aria-label="Go to page, 1 to 14"`);
    expect(pagerHtml(1, 3, 45, 20)).not.toContain("data-page-jump");
  });

  it("has Previous and Next above the table too", () => {
    const top = pagerTopHtml(0, 3);
    expect(top).toContain("Page 1 of 3");
    expect(top).toMatch(/data-page="-1" data-step="prev" aria-label="Previous page" disabled>/);
    expect(top).toContain(`data-page="1" data-step="next" aria-label="Next page">`);
    expect(pagerTopHtml(0, 1)).toBe("");
  });

  it("offers how many rows a page shows, once there are more than the fewest", () => {
    const html = pagerHtml(0, 1, 15, 20, [10, 20, 50]);
    expect(html).toContain("data-page-size");
    expect(html).toContain(`<option value="20" selected>20</option>`);
    expect(html).not.toContain("Previous");
    expect(pagerHtml(0, 1, 8, 20, [10, 20, 50])).toBe("");
  });
});
