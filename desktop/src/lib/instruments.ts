import type { Money, OpeningPosition, Position } from "./api";

/** One security (`maia_read::instruments::Instrument`). */
export interface Instrument {
  id: string;
  /** The ticker shown; null while no source has given one. */
  symbol: string | null;
  isin: string | null;
  cusip: string | null;
  name: string | null;
  currencyCode: string | null;
  kind: Kind;
  createdAt: number;
  updatedAt: number;
}

export type Kind = "etf" | "stock" | "fund" | "bond" | "other";

export const KINDS: [Kind, string][] = [
  ["etf", "ETF"],
  ["stock", "Stock"],
  ["fund", "Fund"],
  ["bond", "Bond"],
  ["other", "Other"],
];

/** A row of the Instruments list: the instrument and its positions. */
export interface InstrumentSummary extends Instrument {
  positions: Position[];
  trades: number;
}

export interface InstrumentTrade {
  transactionId: string;
  date: number;
  side: "buy" | "sell";
  /** The ticker as the trade's source printed it; may be empty. */
  symbol: string;
  quantity: number | null;
  price: number | null;
  amount: number;
  currencyCode: string;
  accountId: string;
  accountName: string;
}

export interface InstrumentIncome {
  transactionId: string;
  date: number;
  type: string;
  amount: number;
  currencyCode: string;
  description: string | null;
  accountName: string;
}

export interface InstrumentOpening extends OpeningPosition {
  accountId: string;
  accountName: string;
  symbol: string;
}

export interface InstrumentDetail extends Instrument {
  aliases: { source: string; symbol: string }[];
  positions: Position[];
  trades: InstrumentTrade[];
  income: InstrumentIncome[];
  openings: InstrumentOpening[];
}

/** What `POST /instruments/:id/merge` would move. */
export interface MergePlan {
  from: Instrument | null;
  into: Instrument | null;
  trades: number;
  income: number;
  aliases: number;
  openings: number;
  /** Keys `into` lacks and takes: "symbol", "isin", "cusip", "name", "currency_code". */
  fills: string[];
}

/** What an instrument is called: its ticker, else "no ticker". */
export function label(i: Pick<Instrument, "symbol">): string {
  return i.symbol ?? "no ticker";
}

export function kindLabel(kind: string): string {
  return KINDS.find(([k]) => k === kind)?.[1] ?? "Other";
}

/** Whole shares as integers, fractional ones without trailing zeros. */
export function shares(quantity: number): string {
  return Number.isInteger(quantity) ? quantity.toLocaleString("en-US") : String(Number(quantity.toFixed(6)));
}

function amount(value: number): string {
  return value.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** Sums per currency, in the order the currencies first appear; a currency
 *  any of whose parts is unknown (null) stays unknown. */
export function perCurrency(parts: [currency: string, value: number | null][]): Map<string, number | null> {
  const out = new Map<string, number | null>();
  for (const [currency, value] of parts) {
    const sum = out.has(currency) ? out.get(currency)! : 0;
    out.set(currency, sum === null || value === null ? null : sum + value);
  }
  return out;
}

/** "4,235.80 EUR + 218.00 USD"; "unknown" for an unknown sum, "–" for none. */
export function moneyText(sums: Map<string, number | null>): string {
  if (sums.size === 0) return "–";
  return [...sums]
    .map(([currency, value]) => (value === null ? "unknown" : `${amount(value)}${currency ? ` ${currency}` : ""}`))
    .join(" + ");
}

/** What is held of one instrument over every account that holds it. */
export interface Held {
  shares: number;
  /** What the shares held cost, per currency. */
  paid: Map<string, number | null>;
  income: Map<string, number | null>;
  gain: Map<string, number | null>;
  /** The accounts' names, each once. */
  accounts: string[];
}

export function held(positions: Position[]): Held {
  const open = positions.filter((p) => p.quantity !== 0);
  return {
    shares: positions.reduce((sum, p) => sum + p.quantity, 0),
    paid: perCurrency(open.map((p) => [p.currencyCode ?? "", p.costBasis])),
    income: perCurrency(positions.flatMap((p) => p.income.map((m: Money): [string, number] => [m.currencyCode, m.amount]))),
    gain: perCurrency(positions.filter((p) => p.trades > 0).map((p) => [p.currencyCode ?? "", p.realisedGain])),
    accounts: [...new Set(positions.map((p) => p.accountName))],
  };
}

/** "Bought 3 SPX at 455.64"; a trade printed with no ticker takes the
 *  instrument's. */
export function tradeText(t: InstrumentTrade, instrument: Pick<Instrument, "symbol">): string {
  const verb = t.side === "buy" ? "Bought" : "Sold";
  const symbol = t.symbol || label(instrument);
  const quantity = t.quantity === null ? "" : `${shares(t.quantity)} `;
  const price = t.price === null ? "" : ` at ${amount(t.price)}`;
  return `${verb} ${quantity}${symbol}${price}`;
}

const KEY_NAMES: Record<string, string> = {
  symbol: "the ticker",
  isin: "the ISIN",
  cusip: "the CUSIP",
  name: "the name",
  currency_code: "the currency",
};

/** What merging moves, one line each, for the confirmation. */
export function mergeLines(plan: MergePlan): string[] {
  const count = (n: number, one: string, many: string): string => `${n === 0 ? "No" : n} ${n === 1 ? one : many}`;
  const into = plan.into ? label(plan.into) : "the other";
  const lines = [
    count(plan.trades, "trade", "trades"),
    count(plan.income, "income line", "income lines"),
    count(plan.aliases, "spelling", "spellings"),
    count(plan.openings, "opening position", "opening positions"),
  ];
  if (plan.fills.length) {
    const keys = plan.fills.map((f) => KEY_NAMES[f] ?? f);
    const list = keys.length === 1 ? keys[0] : `${keys.slice(0, -1).join(", ")} and ${keys[keys.length - 1]}`;
    lines.push(`${into} takes ${list}`);
  }
  return lines;
}

/** The CUSIP a North American ISIN carries: its characters 3 to 11. */
function cusipOf(isin: string | null): string | null {
  return isin && /^(US|CA)[0-9A-Z]{9}\d$/.test(isin) ? isin.slice(2, 11) : null;
}

/** Whether `b` may be merged into `a`'s place: no key, or the CUSIP inside a
 *  US ISIN, says they are different securities (`instruments::merge_plan`). */
export function mergeable(a: Instrument, b: Instrument): boolean {
  const differ = (x: string | null, y: string | null): boolean => !!x && !!y && x !== y;
  if (a.id === b.id || differ(a.isin, b.isin) || differ(a.cusip, b.cusip)) return false;
  const cusip = (i: Instrument): string | null => i.cusip ?? cusipOf(i.isin);
  // Only an ISIN on one side and a CUSIP on the other is left to compare.
  if (a.isin && !b.isin && b.cusip) return cusipOf(a.isin) === b.cusip;
  if (b.isin && !a.isin && a.cusip) return cusipOf(b.isin) === a.cusip;
  return !differ(cusip(a), cusip(b));
}
