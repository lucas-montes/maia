# Statement PDFs: readings, choosing one, reading again

Firstrade (Apex Clearing) PDF statements only; CSV exports and other sources
have no readings. How a PDF becomes rows is in `src/statements/firstrade_pdf.rs`;
staging and the entry statuses are in [entry-lifecycle.md](entry-lifecycle.md).

## From PDF to staged entries

| # | Step | Code |
|---|---|---|
| 1 | `pdftotext -layout` turns the PDF into text, one page per form feed | `pdf_to_text` |
| 2 | Code reads the period and the cash at the start and end (`Cash account <opening> <closing>`) | `read_header` |
| 3 | Code keeps the pages with the `TRANSACTION DATE` header or a `SYMBOL/` column (the holdings table), drops disclosures and account-number lines, and cuts out "Executed Trades Pending Settlement" (its `TRADE SETTLEMENT` header to its `Total` line, across a page break) | `activity_text` |
| 4 | The strategy that reads new statements reads the kept text into rows and the holdings held at the period end (`symbol`, `cusip`, `name`, `quantity`, `price`, `value`; `PdfExtract.holdings`), step by step, each step one model (`generate_json_waiting`: a short rate limit is waited out) | `run`, `read` |
| 5 | Each reading is checked: start cash + every row's credit − debit − tax withheld = end cash, and every row inside the period | `reconcile` |
| 6 | Each answer that adds up better than the current reading replaces it (cash first, then the number of problems); the strategy's logic decides whether more steps read it: `first` stops at the first answer, `untilComplete` once the current reading adds up, `every` never ([../receipts/reading.md](../receipts/reading.md#strategies)) | `run`, `answer`, `adds_up_better`, `ai_setup::stops` |
| 7 | The kept reading becomes the file's current reading (`document_reads.current_json`) and its rows are staged | `set_current`, `firstrade::parse` |

**Holdings.** A row is matched to a holding by CUSIP, else by the start of its
description (`firstrade::holding_of`, `PdfHolding::names`). The holding gives
the row its name and, when the model printed no ticker, a `"ticker"` in the
metadata; the printed symbol stays, as it is part of the line's fingerprint.
The statement keeps them in `parsed["holdings"]`: they resolve instruments when
it is saved and are checked against the trades when it is shown
([trades.md](trades.md#holdings-check)). The final JSON shows them; rows the
user fixed keep the current reading's holdings.

Pending trades are cut because they have moved no cash yet: the statement's
cash leaves them out, and the next statement lists each one under Buy / Sell,
dated the day it settled.

**The instruction** (`firstrade_pdf::SYSTEM`) names the amount columns in
order (QUANTITY, PRICE, DEBIT, CREDIT), says which actions are debits and which
credits, that a DIVIDEND's per-share rate is its price, that an empty column is
null (never 0), and asks the model to check each section against its `Total`
row. Written after gemma4:e2b put credits in `price`, left the BOUGHT debit out
and skipped `holdings`. The schema reaches OpenAI-style servers as described in
[../receipts/reading.md](../receipts/reading.md#what-the-model-is-asked-and-the-cleaning).

`<reader>` fingerprints the page text, the instructions and the schema sent.
Every step is a move of the reading state machine ([../reading-state-machine.md](../reading-state-machine.md)), keyed by the file's `source_hash`. The same bytes read the same way reuse the current reading; a change to any of
the three reads the PDF again on the next drop.

## Every reading: `statement_readings`

Server-only, migration v28, written by `src/statement_readings.rs`. One row per
model call, usable or not, keyed by the file's `source_hash` (a PDF is read
before its statement row exists).

| Column | Meaning |
|---|---|
| `run_id`, `position`, `cause` | the step it belongs to, its place in it, and `import`, `reread`, `resume` or `scheduled` (`escalate` on rows from before v35) |
| `model_id`, `provider`, `model` | the config id, the provider, the provider's model name |
| `outcome`, `error` | `ok`, or an `ai::Failure` and its message |
| `raw_text` | the model's own text |
| `parsed_json` | the JSON it returned, as returned (not passed through `PdfTransaction`) |
| `checks_json` | what does not add up in that reading; `[]` when it reconciles |
| `input_text` | the page text it was sent |
| `reader` | the fingerprint above |
| `duration_ms`, `*_tokens` | as for receipts |

The saved reading names the row it came from (`PdfExtract.reading_id`), or
`merged` (`statement_readings::MERGED`) when the user fixed it or put it
together. A `merged` reading is never replaced by a model's answer
(`firstrade_pdf::answer`): reading again only adds a reading to compare.

## Endpoints

| Route | Does |
|---|---|
| `GET /statements/:id/readings` | every reading with its JSON, text and checks; `state` and `lastFailure` (the machine); `current` (the reading staged); `final` (the reading staged: `transactions`, `readingId`, `by`, `fixed` once the user fixed it); `header` (period, cash); `reading` (a model is reading it now); `strategies` (the statement strategies: `id`, `name`, `logic`, `available`, `automatic`) |
| `POST /statements/:id/read {strategy?}` | reads again with that strategy, else the one that reads new statements; `202`; `404` for an unknown strategy; `503` with none, or when none of its steps can run; `409` while one is under way. An answer is staged when it adds up better than the current one and the user has not fixed it. The desktop's Read ▾ (file page and the list's ticked PDFs) offers the strategies |
| `PUT /statements/:id/reading {readingId \| transactions}` | stages the statement again from that reading, or from the user's rows (saved as `merged`); answers with what does not add up |

**Staging again** (`statements::restage_firstrade_pdf`): the same bytes are
normally a no-op; here they are staged with `store::Staging::ReadAgain`, which
takes the re-read branch: the header is updated, derived lines are replaced, and lines already imported or
skipped stay (lines are keyed by fingerprint, so an unchanged row is not
staged twice). The file is then moved to the folder its state calls for
(`watch::reconcile_files`).

## The desktop

The file page of a Firstrade PDF (`views/statements/detail.ts`) shows the
final JSON under the file, the Cash block (start + the entries against the end
printed) and the entries, each fixable in place; see
[entry-lifecycle.md](entry-lifecycle.md#the-desktop). Read ▾ reads it again with
a strategy; the page polls until it is done. Compare with models
(`lib/statementCompare.ts`) puts the final beside one reading at a time:
- rows paired by date, action and amount (the pairing is shared with the
  receipts' Compare, `receiptCompare.pairRows`); rows equal once empty fields
  are left out count as the same;
- only what differs, or everything; a row taken across with ←, "Keep mine"
  undoes it; the cash check is worked out as you take;
- "Save final" sends the reading's id when the result is that whole reading,
  else the rows.

## Known gaps

- Firstrade only. Another bank's PDFs need their own header rules, page filter
  and instructions.
- One request per statement: a long activity section goes to the model in one
  piece. Reading page by page, and checking each section against its printed
  `Total`, is not done.
- Scanned PDFs (no text) are not read.

See also: [entry-lifecycle.md](entry-lifecycle.md), [trades.md](trades.md),
[../receipts/reading.md](../receipts/reading.md)
