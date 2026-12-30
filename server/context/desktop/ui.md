# Desktop UI (`desktop/`, crate `maia-ui`)

The Tauri app. Plain TypeScript, Tailwind v4, daisyUI (themes off; only its dialog and toast
remain in `lib/overlay.ts`), Chart.js. No UI framework. The window reads `maia.db` read-only
through `maia-read` (Tauri commands in `src-tauri/src/lib.rs`) and writes through the
server's HTTP API. New desktop reads go in `maia-read` (see Decisions in `context-map.md`).

## Shell

- `main.ts` mounts the shell (`shell/shell.ts`) and starts the hash router (`router.ts`).
  Every visit gets a fresh element; leaving a changed form asks first (`lib/leave.ts`).
- Addresses are `#/<view>` and `#/<view>/<id>` (`lib/address.ts`); `new` opens an empty form.
  Going back to a list restores its search, filters, page and scroll (`ui/listState.ts`).
- Sidebar (`shell/nav.ts`, `shell/sidebar.ts`): every group always open. Overview on top;
  To process (Receipts, Statements, with counts of work waiting); Plan (Calendar, Goals);
  Money (Transactions, Accounts, Instruments, Simulations, Exchange rates); Food (Meals, Recipes,
  Ingredients, Prices, Products, Stores); Body (Workouts, Templates, Exercises, Weight);
  Library (Notes, Links, Tags, Backups); AI (Strategies, Scheduled reading, Models, Field trust,
  Model errors); System (History, Workflows, Suggestions with its open count); Settings at the bottom, saying "Offline" when the server
  does not answer. Counts and status are read again on every page change and every 30 s.
- The right side of the window is kept free for an agent chat drawer (about 380 px), not built
  yet. Pages size to the main area (`container: main` on `.app-main`, `@container main` rules),
  never to the window, so the drawer needs no page changes.

## The standard

Every page follows these rules; the parts that implement them are in `src/ui/`.

| Part | Rule | Code |
|---|---|---|
| List page | One title, main button top right (or "Edit on the phone"). One row of search, filters (applied as they change) and the count. A table: aligned columns, numbers right, one line per row | `ui/listPage.ts` |
| Paging | No endless lists. Count "21–40 of 152", Previous, first/last and two pages each side, Next, "Go to page" from 8 pages, 10/20/50 rows (20 first, remembered per list). Arrow keys turn pages; search and filters go back to page 1; a group running onto the next page repeats "continued" | `ui/pager.ts`, `ui/listState.ts` |
| Ordering | Column names are buttons: up, down, back to the list's order (`aria-sort`). Blanks last. Groups are not drawn while ordered. Not on tables whose order is their meaning (receipt lines, statement entries, sets, recipe parts) | `ui/sort.ts` |
| Large or small | Small = its row shows all of it (about four short fields, nothing nested): edited in place. Everything else is large and has its own page | |
| Item page | Title is a path, "Ingredients / Chicken breast"; its first part returns to the list as it was. Previous/Next walk the list. A page's own buttons (`actions`, such as "Merge into…") sit before Edit, top right | `ui/itemPage.ts` |
| In place | New adds an editable row on top; Edit turns the row into fields; Save/Cancel at its end; Enter saves, Escape cancels; one row at a time; errors under it | `ui/listPage.ts` (`inPlace`) |
| Form | Edit turns the page into the form; New is the same form empty. Label above, unit beside it, errors under the field. Save/Cancel top right; Delete or Archive last, saying what else goes | `ui/form.ts` |
| Buttons | Main, normal, danger; one size. Pop-ups only to confirm a delete or pick something. A button ending in ▾ drops a short menu under it to choose how (Read ▾: a strategy). A field that finds one thing as you type drops its results under it, ↑ ↓ Enter Esc, an action such as Create last (a receipt line's product) | `ui/parts.ts`, `ui/picker.ts`, `ui/menu.ts`, `ui/combobox.ts`, `lib/overlay.ts` |
| States | Done, waiting for you, failed, in progress: one color each, always with a word | `stateLabel` in `ui/parts.ts` |
| Empty | Empty lists say how to fill them; pages the phone manages say "Edit on the phone" | `emptyList`, `phoneNote` |
| Switch | A few choices side by side (Month/Week/Day) | `.ui-switch` in `styles/parts.css` |
| Range | A range of days under the title when it governs the whole page: Last 30 days (first), 12 weeks, 12 months, All time, Custom with two dates (a first day after the last moves the last). Whole local days, kept in the list's filters as `range` ("30", "custom:2026-10-01:2026-10-31"); the figures and charts above (`above` gets it), the list and the count follow it; an empty range says so. Used by Meals; the Overview chart will reuse it | `ui/range.ts`, `ListPage.range` in `ui/listPage.ts` |
| Queues | Receipts and Statements: rows with stages, progress and an optional Issue filter (tick boxes with counts); a review page with its buttons on top. Receipts show the picture and the final JSON at once (see `receipts/matching.md#the-desktop`); statements a link that opens the file and the final JSON under it (see `statements/entry-lifecycle.md#the-desktop`) | `ui/queuePage.ts`, `ui/review.ts` |

## Colors and appearance

- The phone's 13 color roles as CSS variables `--p-*`, set by `lib/theme.ts` from the palette on
  screen; `styles/tokens.css` names them for Tailwind (`canvas`, `surface`, `control`, `raise`,
  `fg`, `muted`, `line`, `hairline`, `*-text`). Data colors are `--p-data-N`. No view has a
  fixed color.
- Palettes and the base16 mapping are ported from `mobile/lib/src/ui/palettes.dart`
  (`lib/palettes.ts`); the default is the phone's custom Dracula, light is Alucard. Every text
  color holds 4.5:1 (tested). Bright colors are for data and what needs the user; panels and
  controls are stepped down (`uiColors`).
- `$XDG_CONFIG_HOME/maia/appearance.json` holds mode, dark and light palette and custom colors
  (`src-tauri/src/appearance.rs`, `lib/appearance.ts`). Light/dark, contrast and reduced motion
  follow the desktop portal live; dark without a portal. A file managed by Nix (a link or
  read-only) or with a mistake in it is never written over. Settings › Appearance edits it.
- Charts use one style (`ui/chart.ts`, `lib/chartTheme.ts`): past dimmed, the current day or
  week in full color, a dashed usual level; they redraw when the palette changes.

## Pages

| Page | What it is | Code |
|---|---|---|
| Overview | The day as a timeline on the left (overdue and untimed above it); beside it sync, what waits (receipts, statements, suggestions), the last run of "Read what is left" in one line, then Your days: the range control and one lanes chart over it (energy: eaten, its trend, TDEE by formula and seen; macros; weight; training; spending), lanes can be hidden, a readout for the day pointed at, and where TDEE comes from (`context/energy.md`) | `views/dashboard.ts`, `lib/energy.ts`, `laneChart` in `ui/chart.ts`, `maia-read` `overview.rs` (overdue, last scheduled run) and `energy.rs` |
| Settings | Sections in a left column, the open one beside: Sync (pairing code, each phone's last sync, how many phone backups are kept), Appearance, Mail accounts, Money imports, Storage. Nix values read-only | `views/settings/` |
| AI | One page each, laid out like a Settings section without the list, saved to the server at once (`receipts/reading.md`): Strategies (the receipt and statement strategies with their steps, the one that reads new documents, the matching routes), Scheduled reading (opens the workflow "Read what is left" in `views/workflows.ts`: the window, the strategy per kind and the tries in its Edit form, Run now, the runs, and under them each cloud service's calls today and its daily limit, `views/ai/cloudCalls.ts`), Models (health, figures, a model's own calls a day, the local unload pause), Field trust, Model errors | `views/ai/`, `lib/aiSetup.ts` |
| History | System group. Changes and What happened (signals, kept 30 days) as a switch; a range, filters by kind of item, kind of change, who, model; pages from the server (`maia_read::history`). Undo on a row where the server can (`undo` on the entry: a receipt effect, a product's latest ingredient link), after a dialog saying what it does. A change opens on its own page `#/history/<event id>`: about it (when, item, the other item, who, the run, stands or undone), the fields before and after (ids shown by name or left out), what Undo does, the changes made with it; Back returns to the list as it was or to the item page it was opened from; Previous and Next walk that list. Item pages with `history` in `mountItemPage` (Products, Ingredients, Stores) end with a History section, 6 rows a page; the receipt's History pane adds "Every change, with who and when" under its own list of changes | `views/history.ts`, `ui/history.ts`, `lib/history.ts` |
| Workflows | System group, under History. A paged list (name with "server's" on the server's own, when it runs in words, its steps, last run and state, On), filters On, Off, Last run failed, a Turn on/off row button. A workflow is a large item: its page has About (made by, On switch, last run, tries), When, Only if and Then as sentences, and its runs paged (10 a page); Run now; Edit turns the page into one form: name, tries, then rows of triggers, conditions and steps (moved Up/Down), each step's settings drawn from its schema, errors under the field (the server's 400 too). The server's own cannot be deleted. A run opens on its own page `#/workflows/run:<id>`: about it (state, next try, started by, took, events handled), what went wrong, steps, what it was given, the changes it made (History filtered by run); Try again now while a retry is due | `views/workflows.ts`, `lib/workflows.ts` |
| Suggestions | System group, under Workflows (`views/suggestions.ts`, `lib/suggestions.ts`). Paged from the server (`GET /suggestions`): state (Open by default), kind and origin filters; each row: what it is about (linked), the suggestion, why, how sure, from (origin · model), Accept and Reject on hover; ticks for many (`POST /suggestions/decide`, refused ones stay ticked). A new ingredient's Make… opens the ingredient form filled from its name and Open Food Facts' draft; saving accepts with the ingredient made, which links the product. A switch for Open Food Facts lookups (`/suggestions/settings`). Below: how far matching has got and accepted/rejected per kind and origin (`get_suggestion_counts`, `maia_read::suggestions`). The open count also on the Overview's Waiting, the sidebar and the Products page | `views/suggestions.ts` |
| Receipts, Statements | Queues (above). Receipts: shop, date, lines, total, payment and details as blocks; a line opened in place; open lines settled one by one; the final JSON compared with each model's reading and fixed by hand. Statements: one row per dropped file; the file page as a receipt's: Account, Period, Cash, Entries and Details blocks, an entry opened in place, open entries settled one by one, the final JSON compared with each model's reading and fixed by hand (PDFs; a CSV has no reading options) | `views/receipts/`, `views/statements/` |
| Calendar | Month grid, week and day; the nearest timed task beside it. A task (event) is an item page that returns to its day; one-off events are created, edited and deleted here, repeating ones only on the phone. Recurrence is expanded on the page (`lib/recurrence.ts`) | `views/calendar.ts`, `views/taskPage.ts` |
| Goals | Read-only. List by state with progress, latest value, tasks done, end date; a goal's page has progress and its chart, the recorded values, its tasks, notes and workouts. Progress is the latest value recorded by hand, as on the phone (`lib/goals.ts`); the server does not keep where a self-tracking goal reads from, so those show "–" | `views/goals.ts`, `maia-read` `tasks::goals`, `tasks::goal` |
| Transactions, Accounts | Periods on the left with spent, came in, difference, months and where it went; accounts by what the money holds; institutions in place | `views/transactions.ts`, `views/accounts.ts` |
| Simulations, Exchange rates | One chart of every scenario, a scenario's page with its form beside what it comes to. Rates read-only (the server fetches them), one currency at a time | `views/simulations.ts`, `views/fxRates.ts` |
| Meals, Recipes, Ingredients, Prices, Products, Stores | Meals: a range, its figures (average logged day, the calorie trend, protein, carbs, fat, spend, days logged), calories by macro per day (by week past 62 days) with the trend (7 logged days, 28 by week, today only once over) and the average, where the calories came from, spend per week, then its meals by day; recipes per 100 g and cost; an ingredient's prices by store, added in place; Ingredients' Show filter also lists food products without an ingredient with their prices per 100 g, litre or item (a row opens the product); prices ranked per nutrient, with how many products are priced but unlinked; products as receipts print them | `views/meals.ts`, `foods.ts`, `ingredient*.ts`, `priceComparison.ts`, `product*.ts`, `store*.ts` |
| Workouts, Templates, Exercises, Weight | 26-week calendar over the workouts by week; templates read-only; an exercise's progress and instructions; weight figures and chart over paged weigh-ins | `views/workouts.ts`, `templates.ts`, `exercise*.ts`, `bodyMetrics.ts` |
| Notes, Links, Tags | A note's page reads, writes or both (Markdown, escaped first); links in place, opening never marks read; tags renamed and colored, never deleted | `views/notes/`, `views/urls.ts`, `views/tags.ts` |
| Instruments | Every security, summed over the accounts holding it: ticker with the name under it, ISIN (or CUSIP), kind, held at, shares, paid, income, trades; filters held / sold out and kind. An instrument's page: About (keys, spellings), opening positions, figures, held in (per account), income, trades; Edit (ticker, name, kind, currency; ISIN/CUSIP only while empty) and Merge into… (a picker that leaves out other securities, then a confirmation saying what moves). An account's holdings table links each ticker here and has an Income column | `views/instruments.ts`, `lib/instruments.ts`, `maia-read` `instruments.rs` |
| Backups | The phone's backups the server keeps (`context/overview.md`), newest first: received, rows, preferences, size, or "Could not be read". A backup's page: its figures, rows per phone group and table (the groups mirror `_ownership` in `mobile/lib/src/sync/local_backup.dart`, others under Other), its file and Show in folder. Read-only: the phone sends and restores them | `views/backups.ts`, `maia-read` `backups.rs` |

Managed on the phone only: templates, goals, repeating tasks, meals, weigh-ins. No page has a
`<video>`: it freezes the window (WebKitGTK and GStreamer), so videos open in the system player.

## Window and package

- First window 1280×860, at least 640×480 (`src-tauri/tauri.conf.json`). The desktop entry's
  comment and category come from `bundle.shortDescription` and `bundle.category`.
- Built by Nix as `maia-desktop` (`context/nix/packaging.md`); installed by
  `services.maia.desktop.enable`.

## Checking a change

- `pnpm test` and `pnpm build` in `desktop/`; `cargo test -p maia-read -p maia-ui`.
- Views are driven headless: build with `npx vite build --base ./`, stub
  `window.__TAURI_INTERNALS__.invoke`, and read results back from
  `chromium --headless --dump-dom`; check no overflow at 1440 px, beside a 380 px stand-in
  drawer, and at 800 px.
- `--virtual-time-budget` runs no animation frames, so Chart.js never handles a synthetic
  pointer event there: check hover (such as the Overview readout) in a live headless
  chromium (`--remote-debugging-port`) with `Input.dispatchMouseEvent` from Node.

## Not built

- The agent chat drawer (needs its own plan: model, what it may read, whether it may write).
- A link's saved page text (`GET /urls/:id/content`) is not shown.
- Editing or deleting an ingredient's price.
