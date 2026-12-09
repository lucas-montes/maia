import { escapeHtml } from "./dom";

/* A note's Markdown as HTML: headings, lists (with check boxes), quotes, code,
   rules, links, bold, italic and struck text. Everything is escaped first, so a
   note can never add markup of its own. Links keep only http, https and mailto
   addresses; the page opens them in the browser. */

function inline(text: string): string {
  const codes: string[] = [];
  let html = escapeHtml(text).replace(/`([^`]+)`/g, (_, code: string) => {
    codes.push(`<code>${code}</code>`);
    return `\u0000${codes.length - 1}\u0000`;
  });
  html = html
    .replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (whole, words: string, href: string) =>
      /^(https?:|mailto:)/i.test(href) ? `<a href="${href}" data-external>${words}</a>` : whole,
    )
    .replace(/\*\*(.+?)\*\*|__(.+?)__/g, (_, a?: string, b?: string) => `<strong>${a ?? b}</strong>`)
    .replace(/(^|[^\w*])\*(?!\s)(.+?)\*(?!\w)/g, "$1<em>$2</em>")
    .replace(/(^|[^\w])_(?!\s)(.+?)_(?!\w)/g, "$1<em>$2</em>")
    .replace(/~~(.+?)~~/g, "<s>$1</s>");
  return html.replace(/\u0000(\d+)\u0000/g, (_, i: string) => codes[Number(i)]);
}

const LIST = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;

export function markdownHtml(source: string): string {
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const out: string[] = [];
  let paragraph: string[] = [];
  const flush = (): void => {
    if (paragraph.length) out.push(`<p>${inline(paragraph.join(" "))}</p>`);
    paragraph = [];
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^\s*```/.test(line)) {
      flush();
      const code: string[] = [];
      while (++i < lines.length && !/^\s*```/.test(lines[i])) code.push(lines[i]);
      out.push(`<pre><code>${escapeHtml(code.join("\n"))}</code></pre>`);
      continue;
    }
    const heading = /^(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
    if (heading) {
      flush();
      // A note's own title is the page's h1, so its headings start at h2.
      const level = Math.min(heading[1].length + 1, 6);
      out.push(`<h${level}>${inline(heading[2])}</h${level}>`);
      continue;
    }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      flush();
      out.push("<hr>");
      continue;
    }
    if (/^\s*>/.test(line)) {
      flush();
      const quote: string[] = [];
      for (; i < lines.length && /^\s*>/.test(lines[i]); i++) quote.push(lines[i].replace(/^\s*>\s?/, ""));
      i--;
      out.push(`<blockquote>${markdownHtml(quote.join("\n"))}</blockquote>`);
      continue;
    }
    if (LIST.test(line)) {
      flush();
      const ordered = /^\d/.test(LIST.exec(line)![2]);
      const items: string[] = [];
      for (; i < lines.length; i++) {
        const m = LIST.exec(lines[i]);
        if (m) {
          const task = /^\[( |x|X)\]\s+(.*)$/.exec(m[3]);
          items.push(
            task
              ? `<li class="md-task"><input type="checkbox" disabled${task[1] === " " ? "" : " checked"} aria-label="${task[1] === " " ? "Not done" : "Done"}"> ${inline(task[2])}</li>`
              : `<li${m[1].length >= 2 ? ` class="md-sub"` : ""}>${inline(m[3])}</li>`,
          );
        } else if (/^\s{2,}\S/.test(lines[i]) && items.length) {
          // A wrapped line belongs to the item above it.
          items[items.length - 1] = items[items.length - 1].replace(/<\/li>$/, ` ${inline(lines[i].trim())}</li>`);
        } else break;
      }
      i--;
      out.push(ordered ? `<ol>${items.join("")}</ol>` : `<ul>${items.join("")}</ul>`);
      continue;
    }
    if (!line.trim()) flush();
    else paragraph.push(line.trim());
  }
  flush();
  return out.join("");
}

/** The first line of text worth showing in a list, without its marks. */
export function firstLine(source: string): string {
  const line = source
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l && !/^(```|([-*_])(\s*\2){2,}$)/.test(l));
  return (line ?? "")
    .replace(/^(#{1,6}|>|[-*+]|\d+[.)])\s+/, "")
    .replace(/^\[( |x|X)\]\s+/, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/[*_~`]/g, "");
}
