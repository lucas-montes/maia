# Trades and positions

A broker's statement holds two kinds of money: income (dividends, interest)
and trades. A trade is not income or an expense. The money stays the user's;
it only changes form, from cash to shares or back. Maia books a trade as a
**movement between the broker's two accounts** and derives everything else
(how many shares, what they cost, what a sale gained) from the trades.

Decided: a trade books its cash leg; positions are derived (Decisions in
`context-map.md`).

## What a parser keeps

Every trade line carries:

- **`amount`**: the cash the trade moved, signed by its side. A buy is
  negative and a sale positive, whatever sign the export wrote.
- **`trade`**: a `TradeDetails { side, symbol, quantity, price, isin, cusip,
  name }`; the last three are kept when the source prints them (serde
  default, so older lines still read). The
  quantity is always positive, because the side says which way the shares
  went. The store writes it into the line's `metadata_json` under `"trade"`
  for every source, and `store::stored_trade` reads it back.

| Source | Cash | Fallback when the row has none | Identifiers |
|---|---|---|---|
| Firstrade CSV | `Amount` | quantity × price | ticker |
| Firstrade PDF | the model's credit − debit (`firstrade_pdf.rs`) | none, and a `BOUGHT`/`SOLD` with no cash is informational | the model's ticker (often none) and CUSIP; the holdings table's name and ticker |
| Trading 212 CSV | `Total` (fees included, account currency) | none, because the price is in the instrument's currency | `Ticker`, `ISIN`, `Name` |
| Trading 212 API | the fill's `walletImpact.netValue` | none | ticker |

A Firstrade PDF row keeps the symbol the model printed, even empty, because
the line's fingerprint includes it. The holding's ticker goes into the
metadata as `"ticker"` and the trade is booked under it ([pdf-readings.md](pdf-readings.md)).
A dividend or interest line keeps its security's keys in its metadata too
(`symbol`/`ticker`, `isin`, `cusip`).

**A trade's identity ignores its amount.** Trades used to be staged at 0, and
the fingerprint still takes 0 for them, so a trade staged before keeps its
line id and an older export of it still reads as a duplicate.

## Staging

A trade with its details and some cash is `pending`, like any entry. One with
nothing to book is `informational` (`StatementLineDraft::is_informational`).
That is either a trade with no stored details or one that moved no cash.

A statement holding a trade **read without its details** is read again on the
same bytes. Normally the same bytes are a no-op, but the details can only come
from the bytes, so this is how a file staged by an older build recovers them.
Only `dump/` is watched, so such a file has to be dropped there again.

`match_pending` never looks at trades. A trade's other side is the broker's own
securities account, not a line of any statement, and a buy must not pair with a
deposit that happens to share its amount.

## Booking

`store::import_trade` books one transaction:

| Side | `account_id` | `to_account_id` |
|---|---|---|
| buy | the cash leaf | the securities leaf |
| sell | the securities leaf | the cash leaf |

The transaction is `type = 'transfer'` at `|amount|`, and a `trades` row
(migration v14) records its side, symbol, quantity and price. A transaction
with a `trades` row is a trade. One without is a movement. There is no `kind`
column on `transactions`, because that table syncs with the phone, which would
see the trade as a plain transfer and could push the column back.

- The **cash leaf** is the statement's own account, found the way any import
  finds it (see [account-tree.md](account-tree.md)).
- The **securities leaf** is the root's `type = 'securities'` leaf, created on
  the first trade as `"{institution} Securities"`, with the root's source and no
  external id. A deleted one is an error, like any deleted account an import
  reaches.
- **The user doesn't pick the type.** A request asking for an expense still
  books the trade. A trade with no stored details is refused per entry, never
  booked as an expense or an income.

Before it is recorded, the trade's **instrument** is resolved (below) and
written to `trades.instrument_id`. A trade printed with no ticker takes the
instrument's. Income lines (a dividend naming any key; interest, a fee or
other naming a ticker or an ISIN) are tied to their instrument in
`transaction_instruments`. A CUSIP alone does not tie interest: Firstrade's
cash sweep prints `00099A109`. Saving a statement also resolves the
instruments of the holdings it prints.

The review offers a bookable trade like any entry, labelled `Bought 7 VOO @
500.00` with which way the cash goes. The preview names the securities account
it would create.

## Instruments

An **instrument** (migration v36, server-only, not synced) is one security:
`symbol` (the ticker shown, null until a source gives one), `isin` and
`cusip` (each unique when set), `name`, `currency_code`, and `kind` (`etf`,
`stock`, `fund`, `bond`, `other`). A new one is `etf` when its name says ETF
or UCITS, else `other`.

- **Every key finds it.** A US ISIN is `US` + CUSIP + a check digit (Luhn,
  letters as 10–35), so either gives the other: VOO's `922908363` is
  `US9229083632`. Keys are uppercased and a bad check digit is dropped.
- **`instrument_aliases`** (`source`, `symbol`) records each spelling a source
  prints (`VWCE`, `VWCED_EQ`).
- **Resolution** (`instruments::resolve`, read-only half
  `maia_read::instruments::lookup`) tries the most certain key first:
  1. the ISIN, or the one the CUSIP gives;
  2. the CUSIP;
  3. the source's alias for the ticker;
  4. the one instrument with that ticker whose ISIN and CUSIP do not
     contradict the row's;
  5. otherwise a new instrument.

  The row's missing keys are filled on the instrument. A key that contradicts
  it is reported and never written.
- **Migration v36 backfilled** existing trades (from their line's metadata,
  else `trades.symbol`), opening positions (by symbol and the account's
  source) and imported income.
- **Edit** (`PUT /instruments/:id`): ticker, name, kind and currency change
  freely. ISIN and CUSIP only fill an empty key, must be valid and must be
  free; each fills the other.
- **Merge** (`POST /instruments/:id/merge {into, confirm}`): without
  `confirm` it answers what would move (trades, income, spellings, opening
  positions, and the keys `into` takes); with it, it moves them and deletes
  the first. It is refused when the ISINs or CUSIPs differ (a CUSIP and the
  CUSIP inside the other's US ISIN count), and when both hold an opening
  position in the same account.
- `GET /instruments` lists each with its positions and trade count;
  `GET /instruments/:id` adds spellings, trades, income and openings.

## Positions

`trades::positions` derives every holding of every live securities account at
**average cost**, keyed by account and instrument (by symbol for a trade with
none). Nothing is stored. Each position carries the instrument's ticker, name
and ISIN, and the **income** tied to it, per currency, from transactions in
accounts under the same root (tax booked as an expense counts against it).
`positions_until(day)` is the same at the end of a day.

- A buy adds its cash to the cost.
- A sale takes the average cost of the shares it sold off the cost. The rest
  of its proceeds is the **realised gain**, which is shown and never booked as
  income.
- Fees are inside the cash, so they count in a buy's cost and come out of a
  sale's proceeds. On the same day a buy is counted before a sale.
- A sale of more shares than are accounted for, or a trade with no share
  count, makes the cost and the gain **unknown** (`None`). The desktop shows
  "unknown" in that case, never a number made up from nothing.

### Holdings check

A Firstrade PDF prints what was held at its period end. When the statement is
shown, `maia_read::instruments::holdings_check` compares each holding with
`positions_until(period end)` over the accounts under the statement's root,
and adds a warning for each difference ("VOO: the statement holds 6, the
trades make 2"; "the statement holds none" for a position it does not
print).

### Opening positions

An export rarely reaches back to the first purchase. An **opening position**
(migration v15, `opening_positions`, one per account and symbol), tied to its
instrument since v36, states what an
account held, and what that cost in total, at the **end of a UTC day**. The
position starts from it, and trades on or before that day are taken to be in it.

It is written through the desktop-only
`PUT`/`DELETE /accounts/:id/opening-positions/:symbol`. The `PUT` takes an
`instrumentId`, or resolves the symbol with the account's source. Like the roots, it is
server-only state.

The desktop's holdings table on a securities account shows each instrument
(the ticker, with the name under it, opens the instrument), its part, shares,
average price, cost, realised gain and income. It has the form to state an
opening position. The **Instruments** page lists every instrument summed over
the accounts that hold it; one instrument's page shows its keys, where it is
held, its income and trades, Edit, and "Merge into…".

**Known gap:** the securities account's headline balance still sums its
transfers. Showing the cost there instead needs the cost converted to the base
currency (see the plan's T18 deviation).

## Where the code lives

| Concern | File |
|---|---|
| `TradeSide`, `TradeDetails`, what is informational | `src/statements/draft.rs` |
| the parsers | `src/statements/{firstrade,firstrade_pdf,t212_csv,t212}.rs` |
| staging, re-read, matching, `import_trade` | `src/statements/store.rs` |
| the securities account in the preview | `src/statements/preview.rs` |
| `trades` / `opening_positions` tables | `src/db.rs` (v14, v15; `instrument_id` v36) |
| `instruments`, aliases, `transaction_instruments` | `src/db.rs` (v36) |
| keys, lookup, list, detail, holdings check | `read/src/instruments.rs` |
| resolve, backfill, edit, merge | `src/instruments.rs` |
| the instrument endpoints | `src/handlers/instruments.rs` |
| recording trades, positions, opening positions | `src/trades.rs` |
| the opening-position endpoints | `src/handlers/positions.rs` |
| desktop commands (`list_transactions` join, `list_positions`, `list_instruments`, `get_instrument`, opening writes) | `maia-ui/src-tauri/src/lib.rs` |
| review labels | `desktop/src/lib/statementReview.ts`, `desktop/src/views/statements/` |
| ledger labels | `maia-ui/src/lib/transactionLabel.ts`, `maia-ui/src/views/transactions.ts` |
| positions card | `maia-ui/src/lib/positions.ts`, `maia-ui/src/views/accounts.ts` |
| Instruments page | `maia-ui/src/lib/instruments.ts`, `maia-ui/src/views/instruments.ts` |

See also: [account-tree.md](account-tree.md),
[entry-lifecycle.md](entry-lifecycle.md), [overview.md](../overview.md),
[context-map.md](../context-map.md)
