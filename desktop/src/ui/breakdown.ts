import { escapeHtml } from "../lib/dom";
import type { Flow, Part } from "../lib/money";

/* Drawings of how an amount divides: a bar in parts, blocks sized by share,
   and money flowing in and out of an account. Colors come from the palette's
   CSS variables, so a new palette redraws them. Styles in styles/money.css. */

const amount = (n: number): string => Math.round(n).toLocaleString();

/** The palette's data colors, then a quiet one for "others". */
export function partColor(index: number, part: Pick<Part, "others">): string {
  return part.others ? "var(--p-muted)" : `var(--p-data-${(index % 5) + 1})`;
}

/** One bar divided in parts, with a key under it. */
export function splitBar(list: Part[]): string {
  if (!list.length) return "";
  return `
    <div class="ui-split" aria-hidden="true">${list.map((p, i) => `<i style="flex: ${Math.max(p.value, 0)} 1 0.25rem; background: ${partColor(i, p)}"></i>`).join("")}</div>
    <div class="ui-key">${list.map((p, i) => `<span><i style="background: ${partColor(i, p)}"></i>${escapeHtml(p.name)}<strong>${amount(p.value)}</strong></span>`).join("")}</div>`;
}

export interface Block {
  name: string;
  value: number;
  /** Under the name, on large blocks. */
  detail?: string;
}

/** Blocks whose areas are their shares: the largest first, the rest split in
 *  two at about half the total, again and again, turning each time. */
export function blocks(list: Block[], label: string): string {
  const sorted = list.filter((b) => b.value > 0).sort((a, b) => b.value - a.value);
  const total = sorted.reduce((s, b) => s + b.value, 0);
  if (!total) return "";
  let shade = 0;
  const tile = (b: Block): string => {
    // Darker as they get smaller, so neighbours stay apart.
    const mix = Math.max(28, 72 - 9 * shade++);
    return `<div class="ui-block" title="${escapeHtml(`${b.name}: ${Math.round((b.value / total) * 100)}%`)}" style="flex: ${b.value} 1 0; background: color-mix(in oklab, var(--p-accent) ${mix}%, var(--p-bg))"><strong>${escapeHtml(b.name)}</strong> ${Math.round((b.value / total) * 100)}%${b.detail ? `<small>${escapeHtml(b.detail)}</small>` : ""}</div>`;
  };
  const split = (part: Block[], direction: "row" | "column"): string => {
    if (part.length === 1) return tile(part[0]);
    const sum = part.reduce((s, b) => s + b.value, 0);
    let first = 1;
    let taken = part[0].value;
    while (first < part.length - 1 && taken + part[first].value / 2 < sum / 2) taken += part[first++].value;
    const other = direction === "row" ? "column" : "row";
    return `<div class="ui-blocks-${direction}" style="flex: ${sum} 1 0">${split(part.slice(0, first), other)}${split(part.slice(first), other)}</div>`;
  };
  return `<div class="ui-blocks" role="img" aria-label="${escapeHtml(label)}: ${escapeHtml(sorted.map((b) => `${b.name} ${Math.round((b.value / total) * 100)}%`).join(", "))}">${split(sorted, "row")}</div>`;
}

/** Where an account's money came from, on the left, and where it went, on the
 *  right, each as wide as its amount. What is left over, or what the balance
 *  paid for, balances the two sides. */
export function flowChart(f: Flow, label: string, width = 840): string {
  type Side = { name: string; value: number; color: string }[];
  const came: Side = f.came.map((p) => ({ name: p.name, value: p.value, color: "var(--p-success)" }));
  const went: Side = f.went.map((p) => ({ name: p.name, value: p.value, color: "var(--p-accent)" }));
  const left = f.cameTotal - f.wentTotal;
  if (left >= 1) went.push({ name: "Stayed in the account", value: left, color: "var(--p-muted)" });
  if (left <= -1) came.push({ name: "Taken from the balance", value: -left, color: "var(--p-muted)" });
  const total = Math.max(f.cameTotal, f.wentTotal);
  if (!total) return "";

  const middle = 230;
  const scale = middle / total;
  const slot = (v: number): number => Math.max(v * scale, 20) + 8;
  const height = Math.max(middle, ...[came, went].map((side) => side.reduce((s, e) => s + slot(e.value), 0))) + 4;
  const center = width / 2;
  const top = (height - middle) / 2;
  const inner = Math.min(250, width * 0.3);
  let svg = "";

  const side = (entries: Side, x: number, onLeft: boolean): void => {
    let y = (height - entries.reduce((s, e) => s + slot(e.value), 0)) / 2;
    let at = top;
    for (const e of entries) {
      const thick = Math.max(e.value * scale, 1.5);
      const ny = y + (slot(e.value) - 8 - thick) / 2;
      const [xa, xb] = onLeft ? [x + 8, center - 7] : [center + 7, x];
      const [ya, yb] = onLeft ? [ny, at] : [at, ny];
      const mid = (xa + xb) / 2;
      const f = (n: number): string => n.toFixed(1);
      svg += `<path d="M${f(xa)},${f(ya)}C${f(mid)},${f(ya)} ${f(mid)},${f(yb)} ${f(xb)},${f(yb)}L${f(xb)},${f(yb + thick)}C${f(mid)},${f(yb + thick)} ${f(mid)},${f(ya + thick)} ${f(xa)},${f(ya + thick)}Z" fill="${e.color}" fill-opacity=".3"/>`;
      svg += `<rect x="${f(x)}" y="${f(ny)}" width="8" height="${f(thick)}" rx="1.5" fill="${e.color}"/>`;
      svg += `<text x="${f(onLeft ? x - 10 : x + 18)}" y="${f(ny + thick / 2 + 4.5)}" text-anchor="${onLeft ? "end" : "start"}"><tspan class="ui-flow-name">${escapeHtml(e.name)}</tspan><tspan dx="8">${amount(e.value)}</tspan></text>`;
      y += slot(e.value);
      at += e.value * scale;
    }
  };
  side(came, inner - 8, true);
  side(went, width - inner, false);
  return `<svg class="ui-flow" viewBox="0 0 ${width} ${Math.ceil(height)}" role="img" aria-label="${escapeHtml(label)}">${svg}<rect x="${center - 7}" y="${top}" width="14" height="${middle}" rx="3" class="ui-flow-account"/></svg>`;
}
