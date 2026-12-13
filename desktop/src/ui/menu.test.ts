import { describe, expect, it } from "vitest";
import { menuHtml } from "./menu";

describe("a menu under a button", () => {
  it("draws each item, the usual one marked and one that cannot be chosen off", () => {
    const html = menuHtml(
      [
        { id: "a", label: "Small <models>", detail: "Every step", current: true },
        { id: "b", label: "Gemini", disabled: true },
      ],
      "Read with",
    );
    expect(html).toBe(
      `<div class="ui-menu" role="menu" aria-label="Read with"><button type="button" role="menuitem" data-menu="a" aria-current="true"><span>Small &lt;models&gt;</span><small>Every step</small></button><button type="button" role="menuitem" data-menu="b" disabled><span>Gemini</span></button></div>`,
    );
  });
});
