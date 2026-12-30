import type { MatchingLine, ProductRow } from "./api";
import type { ComboItem } from "../ui/combobox";
import { matches } from "../ui/listState";

/* Which product a receipt line is: what the line's field offers. */

/** The id of the "Create product" row. */
export const CREATE = "@new";

const seen = (n: number): string => `seen ${n}×`;

/** The shop's products a line may be: the likely ones while nothing is typed,
 *  else those whose name or brand has the words typed; always last, creating
 *  one named as typed (or as printed). */
export function lineProductItems(line: Pick<MatchingLine, "name" | "productCandidates">, shop: ProductRow[], query: string, shopName: string): ComboItem[] {
  const found: ComboItem[] = query
    ? shop
        .filter((p) => !p.ignored && matches(`${p.name} ${p.brand ?? ""}`, query))
        .sort((a, b) => b.seen - a.seen)
        .slice(0, 8)
        .map((p) => ({ id: p.id, title: p.name, detail: [p.brand, seen(p.seen)].filter(Boolean).join(" · ") }))
    : (line.productCandidates ?? []).map((c) => ({ id: c.id, title: c.name, detail: [c.brand, seen(c.seen)].filter(Boolean).join(" · ") }));
  return [...found, { id: CREATE, title: `Create product “${query || line.name}”`, detail: `new product of ${shopName}`, action: true }];
}

/** The ingredient to offer for a line's product: the one the server picked
 *  (`likely`), which the line's candidates hold. */
export function likelyIngredient(line: Pick<MatchingLine, "candidates" | "likely">): MatchingLine["candidates"][number] | null {
  return line.likely ? (line.candidates.find((c) => c.id === line.likely) ?? null) : null;
}
