import { invoke } from "@tauri-apps/api/core";
import { formatAddress, goTo } from "../lib/address";
import type { Envelope, Position } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import {
  held,
  kindLabel,
  KINDS,
  label,
  mergeable,
  mergeLines,
  moneyText,
  shares,
  tradeText,
  type Instrument,
  type InstrumentDetail,
  type InstrumentSummary,
  type MergePlan,
} from "../lib/instruments";
import { confirmDialog, toast } from "../lib/overlay";
import type { Values } from "../ui/form";
import { mountItemPage } from "../ui/itemPage";
import { mountListPage } from "../ui/listPage";
import { errorText, facts, section } from "../ui/parts";
import { pickOne } from "../ui/picker";

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const res = await invoke<Envelope<T>>(command, args);
  if (!res.success) throw new Error(res.error ?? "no answer");
  return res.data as T;
}

/** The server's own routes for what only it may change. */
function request<T>(method: "PUT" | "POST", path: string, body: unknown): Promise<T> {
  return call<T>("matching_request", { method, path, body });
}

const day = (ms: number): string => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });

const amount = (value: number, currency: string): string =>
  `${value.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} ${currency}`;

/** The ticker, and the name under it. */
function nameCell(i: Pick<Instrument, "symbol" | "name">): string {
  return `<span class="money-holding"><b>${escapeHtml(label(i))}</b>${i.name ? `<small class="ui-note money-holding-name">${escapeHtml(i.name)}</small>` : ""}</span>`;
}

const note = (text: string): string => `<span class="ui-note">${escapeHtml(text)}</span>`;

function heldTable(positions: Position[]): string {
  if (!positions.length) return `<p class="ui-note">No account has traded it.</p>`;
  const rows = positions
    .map((p) => {
      const currency = p.currencyCode ?? "";
      const money = (v: number | null): string => (v === null ? note("unknown") : escapeHtml(amount(v, currency)));
      const income = moneyText(held([p]).income);
      return `<tr><td><a class="ui-link" href="${formatAddress({ view: "accounts", item: p.accountId })}">${escapeHtml(p.accountName)}</a></td><td class="ui-number">${escapeHtml(shares(p.quantity))}</td><td class="ui-number">${p.quantity === 0 ? note("—") : money(p.costBasis)}</td><td class="ui-number">${money(p.realisedGain)}</td><td class="ui-number">${income === "–" ? note("–") : escapeHtml(income)}</td></tr>`;
    })
    .join("");
  return `<table class="ui-table"><thead><tr><th scope="col">Account</th><th scope="col" class="ui-number">Shares</th><th scope="col" class="ui-number">Paid</th><th scope="col" class="ui-number">Gain from sales</th><th scope="col" class="ui-number">Income</th></tr></thead><tbody>${rows}</tbody></table>`;
}

function details(i: InstrumentDetail): string {
  const sum = held(i.positions);
  const spellings = i.aliases.map((a) => `${a.symbol} (${a.source})`).join(", ");
  const about = section(
    "About",
    facts([
      ["Ticker", i.symbol ?? "none yet"],
      ["Name", i.name ?? "none yet"],
      ["Kind", kindLabel(i.kind)],
      ["ISIN", i.isin ?? "–"],
      ["CUSIP", i.cusip ?? "–"],
      ["Currency", i.currencyCode],
      ["Spellings", spellings || "none"],
    ]),
  );
  const figures = `<div class="instrument-figures">
    <div><small>Shares held</small><b>${escapeHtml(shares(sum.shares))}</b></div>
    <div><small>Paid for them</small><b>${escapeHtml(moneyText(sum.paid))}</b></div>
    <div><small>Income received</small><b>${escapeHtml(moneyText(sum.income))}</b></div>
    <div><small>Gain from sales</small><b>${escapeHtml(moneyText(sum.gain))}</b></div>
  </div>`;
  const income = i.income.length
    ? `<table class="ui-table"><thead><tr><th scope="col">Date</th><th scope="col">What</th><th scope="col">Account</th><th scope="col" class="ui-number">Amount</th></tr></thead><tbody>${i.income
        .map(
          (t) =>
            `<tr><td>${escapeHtml(day(t.date))}</td><td class="instrument-what" title="${escapeHtml(t.description ?? "")}">${escapeHtml(t.description || t.type)}</td><td class="ui-note">${escapeHtml(t.accountName)}</td><td class="ui-number">${escapeHtml(amount(t.amount, t.currencyCode))}</td></tr>`,
        )
        .join("")}</tbody></table>`
    : `<p class="ui-note">No dividends or interest tied to it.</p>`;
  const trades = i.trades.length
    ? `<table class="ui-table"><thead><tr><th scope="col">Date</th><th scope="col">Trade</th><th scope="col">Account</th><th scope="col" class="ui-number">Amount</th></tr></thead><tbody>${i.trades
        .map(
          (t) =>
            `<tr><td>${escapeHtml(day(t.date))}</td><td>${escapeHtml(tradeText(t, i))}</td><td class="ui-note">${escapeHtml(t.accountName)}</td><td class="ui-number">${escapeHtml(amount(t.amount, t.currencyCode))}</td></tr>`,
        )
        .join("")}</tbody></table>`
    : `<p class="ui-note">No trades booked.</p>`;
  const openings = i.openings.length
    ? `<table class="ui-table"><thead><tr><th scope="col">Account</th><th scope="col">Held at the end of</th><th scope="col" class="ui-number">Shares</th><th scope="col" class="ui-number">Cost</th></tr></thead><tbody>${i.openings
        .map(
          (o) =>
            `<tr><td>${escapeHtml(o.accountName)}</td><td>${escapeHtml(day(o.asOf))}</td><td class="ui-number">${escapeHtml(shares(o.quantity))}</td><td class="ui-number">${escapeHtml(o.costBasis.toLocaleString("en-US", { minimumFractionDigits: 2 }))}</td></tr>`,
        )
        .join("")}</tbody></table>`
    : "";
  return `<div class="instrument-side">${about}${openings ? section("Opening positions", openings) : ""}</div>
    <div class="instrument-main">${figures}${section("Held in", heldTable(i.positions))}${section("Income", income)}${section("Trades", trades)}</div>`;
}

async function merge(from: InstrumentDetail, reload: () => Promise<void>): Promise<void> {
  let all: InstrumentSummary[];
  try {
    all = (await call<InstrumentSummary[]>("list_instruments")).filter((o) => mergeable(from, o));
  } catch (e) {
    toast(`Could not load the instruments: ${errorText(e)}`, "err");
    return;
  }
  const picked = await pickOne(
    `Merge “${from.name ?? label(from)}” into…`,
    "The same security under another record. Those with another ISIN or CUSIP are not offered: they are other securities.",
    (search) => {
      const s = search.toLowerCase();
      return all
        .filter((o) => !s || [o.symbol, o.name, o.isin, o.cusip].some((v) => v?.toLowerCase().includes(s)))
        .map((o) => ({
          id: o.id,
          title: label(o),
          detail: [o.name, o.isin ?? o.cusip].filter(Boolean).join(" · "),
          side: `${o.trades} ${o.trades === 1 ? "trade" : "trades"}`,
        }));
    },
    "No other instrument could be the same security.",
  );
  if (!picked) return;
  const into = all.find((o) => o.id === picked.id)!;
  const path = `/instruments/${encodeURIComponent(from.id)}/merge`;
  try {
    const preview = await request<{ merged: boolean; plan: MergePlan }>("POST", path, { into: into.id, confirm: false });
    const moves = mergeLines(preview.plan).join(". ");
    const ok = await confirmDialog(`Merge into ${label(into)}?`, `${moves}. “${from.name ?? label(from)}” is then removed.`, `Merge into ${label(into)}`, "btn-primary");
    if (!ok) return;
    await request("POST", path, { into: into.id, confirm: true });
    toast(`Merged into ${label(into)}`, "ok");
    goTo("instruments", into.id);
  } catch (e) {
    toast(`Not merged: ${errorText(e)}`, "err");
    await reload();
  }
}

function mountInstrument(root: HTMLElement, id: string): () => void {
  return mountItemPage<InstrumentDetail>(root, id, {
    view: "instruments",
    list: "Instruments",
    noun: "instrument",
    load: async (instrument) => {
      const res = await invoke<Envelope<InstrumentDetail>>("get_instrument", { id: instrument });
      if (!res.success) {
        if (res.error?.endsWith("not found")) return null;
        throw new Error(res.error ?? "no answer");
      }
      return res.data ?? null;
    },
    title: (i) => label(i),
    details,
    actions: [{ label: "Merge into…", action: "merge", run: (i, reload) => merge(i, reload) }],
    form: {
      fields: (i) => [
        { name: "symbol", label: "Ticker", value: i?.symbol ?? "", placeholder: "VWCE" },
        { name: "name", label: "Name", value: i?.name ?? "" },
        { name: "kind", label: "Kind", type: "select", value: i?.kind ?? "other", options: KINDS },
        { name: "currencyCode", label: "Currency", value: i?.currencyCode ?? "", placeholder: "EUR" },
        // A key once set is what finds the instrument: it is shown, never changed.
        ...(i?.isin ? [] : [{ name: "isin", label: "ISIN", value: "", placeholder: "IE00BK5BQT80", hint: "Only while it has none; a CUSIP gives it too." }]),
        ...(i?.cusip ? [] : [{ name: "cusip", label: "CUSIP", value: "", placeholder: "922908363", hint: "Only while it has none." }]),
      ],
      save: async (values: Values, i) => {
        const text = (v: unknown): string => (v === null || v === undefined ? "" : String(v).trim());
        const body: Record<string, string> = {
          symbol: text(values.symbol),
          name: text(values.name),
          kind: text(values.kind),
          currencyCode: text(values.currencyCode).toUpperCase(),
        };
        if (text(values.isin)) body.isin = text(values.isin).toUpperCase();
        if (text(values.cusip)) body.cusip = text(values.cusip).toUpperCase();
        await request("PUT", `/instruments/${encodeURIComponent(i!.id)}`, body);
        return i!.id;
      },
    },
  });
}

/** The securities held or traded, with what every account holds of each. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountInstrument(root, item);
  return mountListPage<InstrumentSummary>(root, {
    view: "instruments",
    title: "Instruments",
    noun: ["instrument", "instruments"],
    id: (i) => i.id,
    load: () => call<InstrumentSummary[]>("list_instruments"),
    text: (i) => [i.symbol, i.name, i.isin, i.cusip].filter(Boolean).join(" "),
    filters: [
      {
        name: "held",
        all: "Held or not",
        options: () => [["held", "Held now"], ["gone", "Sold out"]],
        match: (i, v) => (held(i.positions).shares !== 0) === (v === "held"),
      },
      {
        name: "kind",
        all: "Every kind",
        options: (rows) => KINDS.filter(([k]) => rows.some((r) => r.kind === k)),
        match: (i, v) => i.kind === v,
      },
    ],
    columns: [
      { title: "Instrument", sort: (i) => i.symbol ?? "", cell: nameCell },
      { title: "ISIN", sort: (i) => i.isin, cell: (i) => (i.isin ? escapeHtml(i.isin) : i.cusip ? note(`CUSIP ${i.cusip}`) : note("–")), hide: "medium" },
      { title: "Kind", sort: (i) => i.kind, cell: (i) => note(kindLabel(i.kind)), hide: "narrow" },
      { title: "Held at", sort: (i) => held(i.positions).accounts.join(", "), cell: (i) => escapeHtml(held(i.positions).accounts.join(", ")) || note("–"), hide: "medium" },
      { title: "Shares", sort: (i) => held(i.positions).shares, cell: (i) => escapeHtml(shares(held(i.positions).shares)), number: true },
      { title: "Paid", sort: (i) => [...held(i.positions).paid.values()][0] ?? null, cell: (i) => escapeHtml(moneyText(held(i.positions).paid)), number: true },
      { title: "Income", sort: (i) => [...held(i.positions).income.values()][0] ?? null, cell: (i) => escapeHtml(moneyText(held(i.positions).income)), number: true, hide: "narrow" },
      { title: "Trades", sort: (i) => i.trades, cell: (i) => escapeHtml(String(i.trades)), number: true, hide: "narrow" },
    ],
    empty: { title: "No instruments yet", how: "They come with the trades of imported statements." },
    create: null,
    note: "Made from the statements",
  });
}
