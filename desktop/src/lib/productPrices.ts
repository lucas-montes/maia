import type { LinePrice } from "./api";

/** What a price is per, as it reads after the number. */
export function basisWords(basis: LinePrice["basis"]): string {
  return basis === "per100g" ? "100 g" : basis === "perLitre" ? "l" : "item";
}

/** The latest line price; the lines come oldest first. */
export function latestLine(prices: LinePrice[]): LinePrice | null {
  return prices.length ? prices[prices.length - 1] : null;
}

/** The lines since `since` that can be set beside the latest: the same
 *  basis and currency, so per item is never compared with per 100 g. */
export function comparableSince(prices: LinePrice[], since: number): LinePrice[] {
  const latest = latestLine(prices);
  if (!latest) return [];
  return prices.filter((p) => p.seenAt >= since && p.basis === latest.basis && p.currency === latest.currency);
}

/** The cheapest comparable line since `since`; the later of two at the same price. */
export function cheapestLine(prices: LinePrice[], since: number): LinePrice | null {
  let best: LinePrice | null = null;
  for (const p of comparableSince(prices, since)) if (!best || p.value <= best.value) best = p;
  return best;
}

/** Comparable line prices since `since`, oldest first, for a trend. */
export function lineHistory(prices: LinePrice[], since: number): { date: number; value: number }[] {
  return comparableSince(prices, since).map((p) => ({ date: p.seenAt, value: p.value }));
}
