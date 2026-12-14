import { describe, expect, it } from "vitest";
import { comboboxHtml, comboListHtml, moveActive } from "./combobox";

describe("a field that finds one thing", () => {
  it("draws the field, named for the page to find it", () => {
    expect(comboboxHtml("line-2", "What is <KRUH>?", "Find a product")).toContain(`data-combo="line-2"`);
    expect(comboboxHtml("line-2", "What is <KRUH>?", "Find a product")).toContain(`aria-label="What is &lt;KRUH&gt;?"`);
  });

  it("marks the active row and keeps an action apart at the end", () => {
    const html = comboListHtml(
      [
        { id: "a", title: "Yogurt 150g", detail: "seen 6×" },
        { id: "@new", title: "Create product “jogurt”", action: true },
      ],
      1,
      "Products",
    );
    expect(html).toBe(
      `<div class="ui-combo-list" role="listbox" aria-label="Products"><div role="option" data-option="0" class="" aria-selected="false"><span>Yogurt 150g</span><small>seen 6×</small></div><hr /><div role="option" data-option="1" class="is-action" aria-selected="true"><span>Create product “jogurt”</span></div></div>`,
    );
  });

  it("moves round the rows", () => {
    expect(moveActive(0, 1, 3)).toBe(1);
    expect(moveActive(2, 1, 3)).toBe(0);
    expect(moveActive(0, -1, 3)).toBe(2);
    expect(moveActive(0, 1, 0)).toBe(-1);
  });
});
