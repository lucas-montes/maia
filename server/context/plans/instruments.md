# Instruments: the securities held, as their own records

**Status:** done (2026-12-13). T04's real read ran on a copy with the user's statement strategy (gemma4:e2b): the holdings page is sent, holdings are stored, the VOO buy gets its ticker; that model reads the statement poorly (no share counts, the INTC dividend as a trade). Delete this plan once it is
built and committed; the current state then belongs in `statements/trades.md`, the
glossary and `desktop/ui.md`.

## Why

A trade names its security by a bare `trades.symbol` string, and a holding is
the pair (account, symbol), derived each time (`maia-read::trades::positions`).
Nothing records what a security *is*:
- the same fund under two spellings (`VWCE` on one export, `VWCEd_EQ` on
  another) would make two holdings;
- a Firstrade PDF row the model gave no ticker is booked with an empty symbol,
  though its CUSIP was read (the user's VOO buy: `cusip 922908363`,
  `symbol null`);
- dividends and interest keep their security only in the line's
  `metadata_json`, so nothing ties income to a holding;
- there is no name, ISIN or currency to show on the Positions card.

What the sources give today (live data, 2026-12-13):

| Source | Ticker | ISIN | CUSIP | Name |
|---|---|---|---|---|
| Trading 212 CSV | `Ticker` | `ISIN` | no | `Name` column (not kept) |
| Trading 212 API | `ticker` | no | no | no |
| Firstrade CSV | `Symbol` | no | no | no |
| Firstrade PDF | the model's `symbol`, often null | no | the model's `cusip` | in the description |

`trades` now holds INTC, NVDA, VOO, VUAA, VWCE, VWCG.

## Decisions (2026-12-13)

1. **Ticker, ISIN and CUSIP are all keys.** An instrument keeps all three, and
   any of them finds it. A US ISIN is `US` + CUSIP + a check digit, so one
   gives the other (Luhn over the digits with letters as 10–35; VOO's
   922908363 gives `US9229083632`).
2. **Income is tied to its holding** in this plan.
3. **Prices are out of scope**: holdings stay at cost.
4. **Desktop: both** an Instruments page and richer Positions cards.
5. **Firstrade PDFs: the model also reads the holdings table**, to fill
   tickers and to check positions against what the statement says is held.

## Design

- **`instruments`** (server-only, migration v36): `id` (UUID v7), `symbol`
  (the ticker shown), `isin` (unique when set), `cusip` (unique when set),
  `name`, `currency_code`, `kind` (`etf`, `stock`, `fund`, `bond`,
  `other`), `created_at`, `updated_at`.
- **`instrument_aliases`** (`source`, `symbol`) → `instrument_id`: each
  spelling a source prints (`VWCE`, `VWCEd_EQ`). A merge writes one.
- **`trades.instrument_id`**, **`opening_positions.instrument_id`** (nullable,
  added; `symbol` stays as printed). Positions group by instrument.
- **`transaction_instruments`** (`transaction_id` → `instrument_id`): a
  dividend, interest or tax withheld booked from a line that names a security.
- **Resolution** (`instruments::resolve`), most certain key first:
  1. ISIN, or the ISIN the CUSIP gives;
  2. CUSIP;
  3. the source's alias for the ticker;
  4. an instrument with that ticker and no ISIN or CUSIP that contradicts the
     row's;
  5. else a new instrument from what the row says.
  A row's missing keys are filled on the instrument (a ticker learned from a
  CSV, an ISIN from a CUSIP); a key that contradicts the instrument's is never
  overwritten, it is reported. A row with no ticker takes the instrument's,
  so the VOO buy is booked as VOO.
- **Firstrade PDF holdings**: `PdfExtract` gains `holdings` (`symbol`,
  `cusip`, `name`, `quantity`, `price`, `value`) at the period end. The
  instructions change, so the reader fingerprint changes and a PDF dropped
  again is read again (one model call per file). Holdings resolve
  instruments too and fill the activity's missing tickers by CUSIP.
- **Holdings check**: at a PDF's period end, each derived position's quantity
  against the holding printed; a difference is a statement warning ("VOO: the
  statement holds 6, the trades make 5"), like the cash check.

## Tasks

| ID | Task | Boundaries | Done when | Verification |
|---|---|---|---|---|
| T01 | Schema | `src/db.rs` v36: `instruments`, `instrument_aliases`, `transaction_instruments`, `trades.instrument_id`, `opening_positions.instrument_id`; server-only (not in sync) | migrates a copy of the live DB; existing rows work with `instrument_id` null | `db::tests::migration_v36_*`; `maia migrate` on a `.backup` copy |
| T02 | Identity rules | new `instruments` module (in `maia-read` if the desktop reads it): `isin_from_cusip`, ISIN check digit, `resolve` with the order above, filling missing keys, reporting contradictions | each key alone finds the instrument; a contradicting key makes no merge | unit tests with real vectors: VOO 922908363 → `US9229083632`, INTC 458140100 → `US4581401001`, VWCE `IE00BK5BQT80`; a bad check digit is refused |
| T03 | Parsers keep every identifier | `TradeDetails` gains `isin`, `cusip`, `name` (serde default); `t212_csv.rs` keeps `Name`; Firstrade PDF passes the CUSIP; dividends keep theirs | a staged line carries every identifier its source printed; old staged lines still read | parser tests per source; `store::stored_trade` on old metadata |
| T04 | PDF holdings | `firstrade_pdf.rs`: schema and instructions ask for `holdings`; `PdfExtract.holdings`; the activity's null tickers filled by CUSIP from them; the desktop's final JSON shows them | the user's statement read again gives VOO's holding and its buy as VOO | fixture test on `firstrade_pdf` text; one real read with the user's model (cost noted) |
| T05 | Booking and backfill | `store::import_trade` and the income import resolve and write `instrument_id` / `transaction_instruments`; a data step resolves existing trades, opening positions and imported income from their lines' metadata | on the live copy: no trade without an instrument; six instruments for the six symbols; dividends tied | count queries on the DB copy before/after |
| T06 | Positions and the holdings check | `maia-read::trades::positions` by instrument with name, ISIN and income received; the PDF holdings check as a warning | the same quantities and costs as before on the live copy, plus names and income; a planted difference warns | `positions` tests; before/after diff on the DB copy; check test |
| T07 | Endpoints | `GET /instruments` (with holdings), `GET /instruments/:id` (trades, income, aliases), `PUT /instruments/:id` (symbol, name, kind; ISIN/CUSIP only when empty), `POST /instruments/:id/merge {into}` showing what it moves first; opening positions take an instrument | merge moves trades, income, aliases and openings, and positions still add up | handler tests; curl against a standalone server |
| T08 | Desktop design | canvas round: the Instruments page (list, holdings across accounts, income, edit, merge) and the Positions card | the user picked a design | canvas link |
| T09 | Desktop build | Tauri commands, `lib/api.ts`, the Instruments page (a paged table), the Positions card with name, ISIN and income | headless drive with a stubbed invoke shows the live copy's instruments | vitest on pure helpers; `tsc`; headless screenshots |
| T10 | Validation and cleanup | `cargo test --workspace`, `npx vitest run`, `tsc`; context: `statements/trades.md`, `statements/pdf-readings.md` (holdings), glossary (instrument, ISIN, CUSIP), `desktop/ui.md`, `overview.md`; delete this plan | all green; context is current state | test output in the report |

## Risks

- A wrong merge joins two securities' holdings: merge shows what it moves
  before it does.
- A ticker alone is ambiguous (one ticker, two exchanges): it only matches an
  instrument whose ISIN or CUSIP does not contradict the row's.
- Reading the holdings changes the PDF reader's fingerprint: a PDF dropped
  again costs a model call.
- Trading 212's API and CSV may spell a ticker differently: aliases cover it,
  but the first import of each may create a duplicate until merged.
- The backfill reads old line metadata; a line staged before trades kept
  their details has nothing to resolve and stays on its symbol.
