/* What Notes, Links and Tags share: tag colors and short dates. */

/** The colors a tag can have, as the phone stores them (ARGB). */
export const TAG_COLORS: [argb: number, name: string][] = [
  [0xffbd93f9, "Purple"],
  [0xff8be9fd, "Cyan"],
  [0xff50fa7b, "Green"],
  [0xfff1fa8c, "Yellow"],
  [0xffffb86c, "Orange"],
  [0xffff79c6, "Pink"],
  [0xffff5555, "Red"],
  [0xff6272a4, "Grey"],
];

/** A stored ARGB color as CSS, or null for none. */
export function tagCss(argb: number | null | undefined): string | null {
  if (argb === null || argb === undefined) return null;
  return `#${((argb >>> 0) & 0xffffff).toString(16).padStart(6, "0")}`;
}

const day = (d: Date): number => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** "Today, 09:12", "Yesterday", "Mon 7 Dec" within a week, "29 Nov", "29 Nov 2025". */
export function shortWhen(ms: number, now = new Date()): string {
  const d = new Date(ms);
  const days = Math.round((day(now) - day(d)) / 86_400_000);
  if (days === 0) return `Today, ${d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })}`;
  if (days === 1) return "Yesterday";
  if (days > 1 && days < 7) return d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });
  if (d.getFullYear() === now.getFullYear()) return d.toLocaleDateString(undefined, { day: "numeric", month: "short" });
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

/** "0:42", "12:05": a clip's length. */
export function clipLength(ms: number): string {
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** A link's words for where it came from. */
export function linkSource(source: string | null): string {
  const s = (source ?? "").toLowerCase();
  if (!s || s === "manual") return "By hand";
  if (s.includes("chrome")) return "Chrome";
  if (s === "import") return "Import";
  if (s.includes("phone") || s.includes("mobile") || s.includes("android")) return "Phone";
  return source!;
}

/** The address without its scheme and www, for a second line. */
export function linkHost(url: string): string {
  try {
    return new URL(url).host.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** Tags typed as "dev, article" as the JSON list a link stores. */
export function tagWords(text: string): string[] {
  return [...new Set(text.split(",").map((t) => t.trim()).filter(Boolean))];
}
