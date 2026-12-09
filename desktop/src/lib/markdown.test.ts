import { describe, expect, it } from "vitest";
import { firstLine, markdownHtml } from "./markdown";

describe("markdownHtml", () => {
  it("draws headings one level down, lists and paragraphs", () => {
    expect(markdownHtml("# Booked\n- Flights\n- The flat\n\nSome\ntext")).toBe(
      "<h2>Booked</h2><ul><li>Flights</li><li>The flat</li></ul><p>Some text</p>",
    );
  });

  it("escapes what the note holds, inside marks too", () => {
    expect(markdownHtml("<script>x</script> **<b>**")).toBe("<p>&lt;script&gt;x&lt;/script&gt; <strong>&lt;b&gt;</strong></p>");
  });

  it("keeps only safe links", () => {
    expect(markdownHtml("[a](https://x.org/?a=1&b=2) [b](javascript:alert(1))")).toBe(
      `<p><a href="https://x.org/?a=1&amp;b=2" data-external>a</a> [b](javascript:alert(1))</p>`,
    );
  });

  it("leaves code alone", () => {
    expect(markdownHtml("`**not bold**`\n```\n# not a heading\n```")).toBe(
      "<p><code>**not bold**</code></p><pre><code># not a heading</code></pre>",
    );
  });

  it("draws check boxes, numbered lists, quotes and rules", () => {
    expect(markdownHtml("- [x] Done\n- [ ] Not yet\n\n1. One\n2. Two\n\n> Said\n\n---")).toBe(
      `<ul><li class="md-task"><input type="checkbox" disabled checked aria-label="Done"> Done</li><li class="md-task"><input type="checkbox" disabled aria-label="Not done"> Not yet</li></ul>` +
        "<ol><li>One</li><li>Two</li></ol><blockquote><p>Said</p></blockquote><hr>",
    );
  });

  it("reads italics without eating snake_case", () => {
    expect(markdownHtml("*a* _b_ snake_case_name")).toBe("<p><em>a</em> <em>b</em> snake_case_name</p>");
  });
});

describe("firstLine", () => {
  it("skips blank lines and drops the marks", () => {
    expect(firstLine("\n## Still to **book**\nmore")).toBe("Still to book");
    expect(firstLine("- [ ] Call [the shop](https://x.org)")).toBe("Call the shop");
    expect(firstLine("")).toBe("");
  });
});
