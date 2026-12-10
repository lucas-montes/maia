# Plan: desktop-ui-redesign

**Status:** in progress (approved 2026-12-09).

## Change summary

Give the desktop app (`desktop/`, crate `maia-ui`) one way to show information,
one form and one set of buttons, with a regrouped sidebar, a useful Overview,
better chart defaults, and colors the user can change. Today each of the 23
views builds its own layout: forms open as pop-ups, inline or as a separate
page, and buttons and fields come in several sizes.

Every view is restyled and keeps what it can do today. The stack stays plain
TypeScript, Tailwind, daisyUI and Chart.js. Views are converted one at a time,
and the app stays usable after every task.

The right side of the window is kept free for a drawer where the user will talk
to an agent. The chat itself is a separate plan.

Mockups (sample data): https://claude.ai/artifact/Sr6fZcjkjhVG1AHHv41A26, page
Round 2. Still valid: sidebar, shared parts, color settings. Food: page Round 11. **Out of date:** the
details pane on Ingredients (D5) and the choice of Overview charts (D6).

## Decisions

| # | Question | Status |
|---|---|---|
| D1 | Sidebar | **decided**: keep groups, all always open |
| D2 | Groups | **decided**: the table below |
| D3 | Colors | **decided**: customizable; the default is the phone's custom Dracula (`defaultBase16` in `mobile/lib/src/ui/palettes.dart`) |
| D4 | System integration | **decided**: follow XDG. Details proposed in T02 |
| D5a | Right side | **decided**: reserved for the agent chat drawer; no details or forms there |
| D5b | Where an item opens | **decided**: large items as their own page in the main area, with a path back to the list; small ones are created and edited in place |
| D6 | Overview | **decided**: work waiting for the user (receipts, statements), tasks, calories and macros, training volume and calories burned, spending |
| D7 | Light mode | **decided**: follow the system, with Alucard as the light palette |
| D8 | Order | **decided**: Settings, Overview, To process, Library, Body, Food, Money, Plan |
| D9 | Archiving ingredients from the desktop | **decided**: no |
| D10 | Overview layout | **decided**: round 3 B. The day as a timeline on the left; beside it what is waiting, then food, training and spending as rows, without cards. The first version, six equal cards, was rejected |
| D11 | How the palette is used | **decided**: calm, in the whole app. Panels, controls and secondary text are stepped down from the palette (`uiColors` in `lib/theme.ts`); its bright colors are for data and for what needs the user |
| D12 | Settings layout | **decided**: round 4. The sections in a column on the left, each with its state, and the open one beside them. A key is entered in its own row, without an Edit mode. This is the one place with a second column of navigation |
| D13 | Sync | **decided**: a section of Settings, not a page. The Overview has it on top, with the pairing code always visible; the user knows the code holds the API key |
| D14 | Money pages | **decided** (round 8): Transactions = periods on the left (all time, years, months); each shows spent, came in, the difference, month-by-month bars (several months), where it went; filters narrow the period's summary too; a row opens in place. Accounts = by what the money holds (cash with where it came from and went, savings as a line, securities as blocks of holdings), then institutions in place. A cash account's page has a flow chart (12 months, 3 months, this month); a securities account's, blocks of its holdings. Missing categories are replaced by the payee named in the bank's wording |
| D15 | Body pages | **decided** (round 10, 2026-12-09): Workouts = round 10 A with B's calendar on top (26 weeks of days shaded by volume, cardio apart) instead of the 12-week charts, then one list grouped by week with each week's volume and calories; a workout's page shows planned against done per set. Weight = round 10 A: latest 7-day average, 30-day change, height once, a chart of weigh-ins and the 7-day average (3 months, 1 year, all), then a **paginated** table (20 per page, newest first), never an endless scroll. Templates are made and changed **on the phone only** for now: the desktop shows the list and a read-only template page |
| D17 | Lists are paged | **decided** (2026-12-09): no list scrolls on without end. A list is a table in pages. Under it: the count ("21–40 of 152"), Previous, the first and last page and two on each side of the current one, Next, a "Go to page" box from 8 pages, and how many rows a page shows (10, 20 or 50; 20 at first, remembered per list). Beside the count above it: Previous, "Page 2 of 8", Next. Left and right arrows on the pager turn the page. Search and filters go back to page 1. A group that runs onto the next page starts it again, "continued". Every list page is paged, Transactions too; Exchange rates' "Load 100 more" goes with T19 |
| D18 | Food pages | **decided** (round 11, 2026-12-09): Meals = round 11 A: today's kcal, the usual day, today's protein and this week's spend, calories per day (14 days) and spend per week (12 weeks), then every meal by day with each day's totals; a meal's page shows its foods with their share of the calories and cost; logged on the phone. Recipes, Ingredients, Prices and Stores as drawn in round 11: per 100 g of the finished dish and its cost per 100 g; an ingredient's prices by store as a chart, added in their own row; prices ranked per 100 g of a nutrient; a store's details beside its receipts and its latest prices. A cost that leaves out unpriced foods says "≥"; one with none priced is "–" |
| D16 | Library pages | **decided** (round 9, 2026-12-09): Notes = A, a table; a note opens as its own page with Read / Write / Both (Markdown beside how it reads), its tags and voice clips, saved through the server, which rewrites its Markdown file. Links: in place; opening a link never marks it read, a Mark read / Mark unread button does; the list starts on "Not read". A link's tags stay loose words, apart from Tags. Tags: in place, renamed and colored, never deleted from the desktop |
| D19 | Columns order the rows | **decided** (2026-12-09): a table's column names are buttons: pressed once the rows go up, again down, a third time back to the list's own order (▲/▼ beside the name, `aria-sort`). Rows with nothing to order by go last either way. Ordering goes back to page 1, holds while the app runs, and the list's groups (days, weeks) are not drawn while it is on; Meals' time then says the day. Receipts and Statements also filter by status, the last step done. Not ordered: trend sparklines, chips, tables whose order is their meaning (a receipt's lines, a statement's entries, sets, recipe parts). |
| D20 | Exchange rates and Simulations | **decided** (round 12 A, 2026-12-09): Exchange rates = one currency at a time: its latest rate, its change, a chart and every rate in pages; read-only, the server fetches them. Simulations = the usual month, one chart with no change and every scenario, the scenarios under it; a scenario is its own page whose Edit form sits beside what it comes to, which follows each change |

| Group | Pages (current view id) |
|---|---|
| (top) | Overview (`dashboard`) |
| To process | Receipts, Statements |
| Plan | Calendar, Goals |
| Money | Transactions, Accounts, Simulations, Exchange rates (`fxRates`) |
| Food | Meals, Recipes (`foods`), Ingredients, Prices (`priceComparison`), Stores |
| Body | Workouts, Templates, Exercises, Weight (`bodyMetrics`) |
| Library | Notes, Links (`urls`), Tags |
| (bottom) | Settings, which says "Offline" when the server does not answer |

## The standard

**Window.** Sidebar, main area, and room for a drawer on the right. Pages adapt
to the width of the main area, not of the window, so opening the drawer later
(about 380 px) needs no change to any page. No empty drawer is shown before the
chat exists.

**List page.** One title, with the main button at the top right. Below it, one
row with search, filters and the count. Then a table with aligned columns,
numbers on the right, one line per row, in pages (D17). Filters apply as they
change, with no Apply button. No "Back to Dashboard", no second title and no subtitle that
describes the implementation ("From maia.db").

**Large or small.** An item is small when its row can show all of it: up to about
four short fields and nothing nested inside. Everything else is large. Each kind
of item is always one or the other.

**Item page (large).** Clicking a row opens the item in the main area. The title is a
path, "Ingredients / Chicken breast", and its first part goes back to the list
with the same search, filters and scroll position. Previous and Next move
through that list without going back. Edit is at the top right.

**In place (small).** New adds an editable row at the top of the list, and Edit
turns the row itself into fields, under the column names. Save and Cancel are at
the end of the row; Enter saves and Escape cancels. One row is edited at a time,
and errors show under it. Small items inside a large one, such as an ingredient's
prices, work the same way on its page.

**Form (large).** Edit turns the item page into the form, and New opens the same form
empty. Label above the field, with its unit. Errors under their field. Save and
Cancel at the top right; Delete or Archive last, where the page has one today,
saying what else goes. Leaving a changed form asks first. New and Edit offer the
same fields.

**Buttons.** Main, normal, danger; one size. Pop-ups are only for confirming a
delete and for picking something (a store, a transaction, an ingredient).

**States.** Done, waiting for you, failed and in progress each have one color,
always with a word. Empty lists say how to fill them. Pages managed on the
phone say "Edit on the phone" where the main button would be.

## Overview

| Part | Shows | Opens |
|---|---|---|
| To process | Receipts to check, receipts no model could read, statements to import, each with its count; one line when nothing is waiting | The list, already filtered |
| The day | Timed tasks on a timeline with the current time, the next one highlighted; overdue tasks and those without a time above it | The task |
| Food | Today's kcal and macros against the 7-day average (the calorie target is only on the phone); the last 14 days and today as bars; days with nothing logged are gaps | Meals |
| Training | Two charts with the same 12 weeks: volume, and calories burned; empty weeks shown | Workouts |
| Spending | The latest month that has spending, added up by day, against the month before; its largest categories | Transactions |

In every chart the past is dimmed, the current day or week is in full color, and a
dashed line marks the usual level. Volume and calories burned are two charts because
they have different units.

**Calories burned** use the phone's estimate (`estimateWorkoutEnergy` in
`mobile/lib/src/exercise/services/workout_energy.dart`): exercise MET × body
weight × time, completed sets only. The server database already has
`exercises.met`, workout times and `body_metrics`. Workouts that cannot be
estimated are counted in a note under the chart, never drawn as zero.

## Other charts

| Chart | Now | Target |
|---|---|---|
| Exercise progress | On the Dashboard; opens on the first exercise alphabetically; one point per set, planned sets included | On each exercise's page: heaviest completed set per workout, last 6 months |
| Account balance | On the Dashboard; opens on the first account | On Accounts: all accounts, last 12 months. On an account's page: that account |
| Food spend, ingredient price, weight, simulations | Own colors and settings | Same data, shared chart style |

## Pages: now and target

In the order of the work. "Standard" means a list page and an item page; "in
place" means a list page whose rows are edited there.

| Page | Now | Target |
|---|---|---|
| Settings | One long page with its own styles | The sections on the left, the open one beside them (D12): Sync, Appearance, Mail accounts, Models, Money imports, Storage |
| Sync | Own styles | A section of Settings, and the first row of the Overview |
| Overview | Counts, six charts, a list of links | The table above |
| Receipts | Paged table; a receipt replaces the list; correcting is a pop-up | Same table and steps; item page with picture and reading side by side, corrected in place; "Confirm and next" |
| Statements | Filters, feed card, hidden add form; two review screens | Standard, with "Add statement" as the main button; both reviews share one layout |
| Notes | "Edit Note" page that cannot edit | Standard (D16): a table, and a note's own page that writes it |
| Links | Form always on the page | In place (D16): added, edited and deleted in the row; Mark read is a button, opening is not reading |
| Tags | `tasks:0 goals:0 notes:0` text | In place (D16): a column per count, renamed and colored, not deleted |
| Workouts | Detail replaces the list | Standard (D15); the 26-week calendar on top, the list by week |
| Templates | Create field on top, inline edit, a Save per exercise | Read-only (D15): list and template page, "Edit on the phone"; creating, editing and deleting are removed from the desktop |
| Exercises | Four filters and an Apply button, first 100 shown | Standard; live filters, all results reachable; media, instructions and progress on the item page |
| Weight | Chart and rows | Figures and chart above a paginated table (D15) |
| Meals | 50 cards under a chart | Figures and two charts above every meal by day, paged (D18); foods on the item page |
| Recipes | Rows with a pop-up editor | Standard (D18); the ingredients are edited in the form, added with a picker |
| Ingredients | List, detail page, pop-up for New; Edit offers five fields, New ten | Standard (D18); price chart on the item page, prices added there in place; New and Edit offer the same ten fields |
| Prices | Ranked two-line rows | A paged ranking (D18) per nutrient and period; a row's name opens the ingredient |
| Stores | List beside an always-open form; name field on top to create | Standard (D18) |
| Transactions | Two or three lines each, up to 200 | One line each, grouped by day with the net, all reachable; receipt link on the item page |
| Accounts | Accounts nested in "root" boxes; inline forms | List grouped by institution with totals; holdings, transactions and balance on the item page; institutions created and renamed in place; "root" becomes "institution" on screen |
| Simulations | List, chart and table stacked; pop-up editor | Scenarios and comparison chart on the list page; editor as the item page |
| Exchange rates | Table with an add form | In place: added there, as today |
| Calendar | The task replaces the calendar | Same calendar, shared parts; the task is an item page that returns to the same day |
| Goals | Cards | Standard, with progress in the list |

## Constraints and non-goals

- **In scope:** `desktop/`, new reads in `server/read/`, the desktop entry in
  `nix/`, and context files.
- **Out of scope:** the agent chat (its drawer, model, tools and permissions need
  their own plan), the phone app, the database schema, the HTTP API. Pages
  read-only today stay read-only. The only additions are the Overview parts, the
  charts and the color settings listed here.
- **Constraints:** the server is the only writer, and new desktop reads go in
  `maia-read` (see Decisions in `context-map.md`). No UI framework.
- **Days:** count them from local midnight, like the phone (`39b1852`). New
  queries use the same helpers.
- **Other plans:** `mail-and-calendar-accounts` (draft) adds a Mail page, accounts
  in Settings and events in the Calendar, following "The standard". Its Mail page
  mentions a reading pane, which has to fit D5a. Whichever plan reaches the Calendar
  second builds on the other.

## Acceptance criteria

- [ ] AC1: every page is reachable in one click, in the groups of D2.
  - Validate: headless run over every route, comparing sidebar, title and route.
- [ ] AC2: every view uses the shared parts; no view has its own button or field
  sizes or a fixed color.
  - Validate: `grep` over `desktop/src/views` finds no `btn-xs`, `input-xs`,
    `#rrggbb` or old color names (`ink-`, `surface-`).
- [ ] AC3: changing the palette recolors every page and chart without a restart,
  and it survives a restart.
  - Validate: headless screenshots in two palettes; restart the real app.
- [ ] AC4: the app follows a light/dark change on the system while it is open.
  - Validate: change the portal's `color-scheme` with the app running.
- [ ] AC5: the Overview shows the five parts of D6, and its numbers match the phone.
  - Validate: `maia-read` tests for each query; compare one week of calories,
    volume and calories burned with the phone.
- [ ] AC6: everything a view could do before, it still can.
  - Validate: each view's command list, recorded before its task, is still called.
- [ ] AC7: every page works with a 380 px drawer open in a 1440 px window.
  - Validate: headless run with a stand-in drawer; nothing is cut off or overlaps.

**Full validation:** `pnpm test` and `pnpm build` in `desktop/`;
`cargo test --workspace`; `nix build .#maia-desktop`.

## Task stack

Each task is one commit unless it says otherwise. "Headless check" means driving
the built UI in Chromium with a stubbed `invoke`, at 100% and 125% zoom, in a
1440 px window with and without the stand-in drawer, and in an 800 px window.

### 1. Foundation

- [x] T01: `Colors come from one palette` (status:done)
  - Scope: In: the phone's 13 color roles as CSS variables, the palettes and the
    base16 mapping ported from `palettes.dart`, daisyUI and the old color names
    pointed at the roles so unconverted views follow along. Out: choosing a palette.
  - Dependencies: none
  - Done when: the whole app shows the custom Dracula by default.
  - Verify: unit tests for the base16 mapping and for 4.5:1 text contrast in each
    built-in palette; screenshots of every view.
  - Completed: 2026-12-09. `lib/palettes.ts`, `lib/theme.ts`, `lib/chartTheme.ts`. Status and accent colors used as text are moved towards the text color just enough to stay readable.
  - Evidence: 24 palette tests, among them 4.5:1 for every text color of every palette; type-check; screenshots of all 23 views.
- [x] T02: `Read and save the appearance the XDG way` (status:done)
  - Scope: In: `$XDG_CONFIG_HOME/maia/appearance.json` (mode, dark and light
    palette, custom colors), kept apart from the secrets in `config.json`;
    light/dark, contrast and reduced motion from the desktop portal, with live
    changes; dark when there is no portal. A file managed by Nix (a link or
    read-only) is never replaced. Out: the settings page.
  - Dependencies: T01
  - Done when: editing the file and restarting changes the colors, and a system
    change applies at once.
  - Verify: Rust tests for the path, a missing or broken file and a linked file;
    AC4 by hand.
  - Completed: 2026-12-09. `src-tauri/src/appearance.rs`, `lib/appearance.ts`. The page gets its colors before its first paint. A file with a mistake in it is reported and never written over.
  - Evidence: 5 Rust tests and 7 frontend tests; the real app on a private D-Bus with a stand-in portal: dark, then light, then no preference (dark) while open, and a file choosing Nord that a light system does not override.
- [x] T03: `Open an item by its address` (status:done)
  - Scope: In: `#/ingredients/<id>` routes, replacing `lib/focus.ts`; a list keeps
    its search, filters and scroll position; a fresh element per view, so click
    handlers stop piling up on each visit.
  - Dependencies: none
  - Done when: links between views open the right item, and going back restores the list.
  - Verify: headless: visit a view five times, one click fires one action.
  - Completed: 2026-12-09. `lib/address.ts`, `router.ts`. Converted lists keep their search and filters through T04's list state.
  - Evidence: Headless run: six visits to Stores and one click give one request; receipts, ingredients, stores and transactions open by address; back and forward work. The list's scroll position is checked with the shared list page in T04.
- [x] T04: `Build the shared parts` (status:done)
  - Scope: In: list page, item page, form, in-place row, field, buttons, state label, empty list,
    "Edit on the phone"; keyboard, narrow-width and unsaved-change behavior; room for
    the drawer. Out: converting views, the drawer itself.
  - Dependencies: T01, T03
  - Done when: a test page shows every part, with one large and one small item, and the
    user has tried it. **Stop here for review.**
  - Verify: unit tests for previous/next and unsaved changes; headless check.
  - Built: 2026-12-09. `src/ui/` (`listPage`, `itemPage`, `form`, `parts`), `styles/parts.css`,
    `lib/leave.ts`. The test page is `#/parts` in a development build only (`ui/demo.ts`).
  - Evidence: 20 unit tests; 35 checks in a live browser (opening, going back to the same
    scroll position and filters, previous/next, errors, a failed save, unsaved changes, in-place rows);
    no overflow at 1440 px with a 380 px drawer, at 800 px, and at 125% zoom.
- [x] T05: `Regroup the sidebar` (status:done)
  - Scope: In: one list of pages that gives groups, names and titles (Statements
    and Simulations are titled "Maia" today); open groups; counts of work waiting
    on Receipts and Statements; server status on Sync; the top bar removed.
  - Dependencies: T01
  - Done when: AC1 holds.
  - Verify: AC1's check; at 800×600 the sidebar scrolls and the current page is visible.
  - Completed: 2026-12-09. `shell/nav.ts` names every page. The counts are read again on every page change and every 30 s, with the server's status.
  - Evidence: Headless run at 1440×900 and 800×600: all 23 pages open with one click, one page is marked current, and it is in view; tests that every page is listed once and that the counts follow the lists' own rules.

### 2. Settings

- [x] T06: `Add Settings › Appearance` (status:done)
  - Scope: In: mode, palette tiles, custom colors, paste base16, reset; read-only
    with a note when Nix manages the file.
  - Dependencies: T02, T04
  - Done when: a palette change recolors the app at once and survives a restart.
  - Verify: headless check; restart the real app.
  - Completed: 2026-12-09. `views/settings/appearance.ts`. Only colors that differ from the default are saved.
  - Evidence: Headless run: a palette shows at once, is saved and keeps focus; single colors, paste and reset; a failed save goes back and says why; an open chart takes a new palette. Saving and reading the file is covered by T02's Rust tests; picking a color in the real window is left for the user's review.
- [x] T07: `Convert the rest of Settings, and Sync` (status:done)
  - Scope: In: their rows in "Pages". Out: which settings exist.
  - Dependencies: T06
  - Done when: both follow "The standard" and AC6 holds for them.
  - Verify: headless check; save, replace and clear a secret against a temporary config.
  - Completed: 2026-12-09. `views/settings/` has one page per section; `views/sync.ts`. Committed together with T06, whose pages they share.
  - Evidence: Headless run: generating, saving, testing and clearing secrets send only what changed; unknown sections; Sync with its code and copy buttons. No overflow beside the drawer, at 800 px or at 125% zoom.

- [x] T23: `Give Settings its sections column, and merge Sync into it` (status:done)
  - Scope: In: D12 and D13; the server notes when a phone finishes a sync. Out: which settings exist; syncing mail.
  - Dependencies: T07, T09
  - Done when: everything the old Settings and Sync pages could do is in Settings, and the Overview shows each source's last sync.
  - Verify: headless check; a test that only a finished sync is noted.
  - Completed: 2026-12-09. `views/settings/` (`rows.ts` draws, `sections.ts` says what is in each section, `index.ts` runs the page), `lib/pairing.ts`, `lib/syncText.ts`, `styles/settings.css`. Schema v26 `phone_sync`, written by `GET /transactions`, the last thing a phone fetches. `maia-read`'s `sync.rs` reads the times, so they are there while the server is down. Mail shows "Connected" until mail sync writes `last_sync_at`.
  - Evidence: Rust tests of `maia` and `maia-read`; frontend tests; 54 checks in a live browser with a stubbed backend, among them every square of the pairing code; no overflow at 1440, 1060, 800 and 520 px, or at 125%. Not yet tried: scanning the code with the phone, and the real window.

### 3. Overview

- [x] T08: `Give the Overview its data` (status:done)
  - Scope: In: `maia-read` queries for 14 days of calories and macros with gaps,
    weekly volume from completed sets, weekly calories burned with the phone's formula
    and the count of workouts left out, this month against last month, work waiting.
    First confirm what the phone counts as a completed set and which body weight it
    uses for an old workout. Out: the page.
  - Dependencies: none
  - Done when: each query has a test with planned, completed and missing data.
  - Verify: `cargo test -p maia-read`, with the phone's own energy test cases ported.
  - Completed: 2026-12-09. `maia-read`'s `overview.rs` and the `get_overview` command. A set is completed once it has an actual count, time or distance, and every workout uses the latest body weight, both as on the phone. Spending shows the latest month that has any, because transactions arrive weeks later with a statement.
  - Evidence: 6 tests, with the phone's energy cases among them; on the real database it takes 6 ms, 11 of 12 weeks have training, and 9 workouts contain an exercise without a MET.
- [x] T09: `Rebuild the Overview` (status:done)
  - Scope: In: the five parts; one chart style using the palette. The exercise and
    account charts leave the Overview here and stay reachable on their current pages
    until T14 and T18 (Accounts has its own chart already; the exercise chart moves to
    Exercises unchanged).
  - Dependencies: T04, T05, T08
  - Done when: AC5 holds. **Stop here for review.**
  - Verify: headless check with full, little and no data.
  - Completed: 2026-12-09. `views/dashboard.ts`, `ui/chart.ts` (the one chart style), `lib/overviewText.ts`. Exercise progress moved to the Exercises page; the account chart was already on Accounts. The receipt and statement links open the whole list; filtering them belongs to T10 and T12.
  - Evidence: 6 wording tests; headless run with full, little and no data, and with a failing read; no overflow at 1440 px, beside the drawer, or at 800 px and 125%; the real app draws it from the real database.
  - Redesigned the same day (D10, D11): `lib/timeline.ts` places the tasks, `glanceBars` and `glanceLine` in `ui/chart.ts` draw the charts. 27 new tests (overlaps, the day's edges, text contrast on panels and controls in every palette) and 16 browser checks.

### 4. Pages

- [x] T10: `Convert Receipts` (status:done, 2026-12-09). Read `receipts/matching.md` first;
  confirming, correcting, matching and undo keep their rules. Dependencies: T04
  - Layout = round 6 on the canvas, chosen by the user: a list with each receipt's progress, and a page with
    every button on top, the steps (decided, by whom, left), and the picture, the raw JSON or both.
  - Shared with T12: `ui/queuePage.ts` (list with stages and progress), `ui/review.ts` (top rows, steps, JSON),
    `ui/picker.ts` (choose one, ask a few fields), `styles/review.css`. The page is `views/receipts/`.
  - Evidence: 12 new tests; 41 browser checks on stubbed data; every create, edit and delete on a throwaway
    server; no overflow at 1440 px, beside the drawer, at 800 px, or at 125%.
- [x] T11: `Split statements.ts into files` (status:done, 2026-12-09: `views/statements/`, every line compared). 1,900 lines; no change in
  behavior. Dependencies: none
- [x] T12: `Convert Statements` (status:done, 2026-12-09). Read `statements/entry-lifecycle.md`
  first. Dependencies: T10, T11
  - Layout = round 6: one row per dropped file with its progress; the file's page has every button on top, the
    steps, and one table grouped by account, with the raw JSON alone or beside it. The single-statement review is
    gone: a feed's statement opens as a file of one. `views/statements/{list,detail,data}.ts`, `lib/statementSteps.ts`.
  - Evidence: 7 new tests; 40 browser checks on stubbed data; on a throwaway server the server read the repo's
    sample export, and choosing an account, importing, skipping, ignoring and deleting all worked; no overflow at
    1440 px, beside the drawer at 125%, or at 800 px; light mode.
- [x] T13: `Convert Notes, Links and Tags` (status:done 2026-12-09). Dependencies: T04
  - Built: layout D16 (canvas Round 9). `views/notes/{index,note}.ts`, `views/urls.ts`, `views/tags.ts`,
    `lib/markdown.ts` (escaped first; only http, https and mailto links), `lib/library.ts`, `styles/library.css`.
    `maia-read`: notes come with their live tags and clips; tags skip deleted ones and count only live
    tasks, goals and notes. New desktop commands: `save_note`, `delete_note`, `note_clip` (via
    `GET /notes/audio/:id`), `note_file`, `open_note_file`, `save_tag`, `set_url_read` (replaces
    `mark_url_read`), `update_url`. The list page gained `rowButtons`, `onRowAction`, `initialFilters`.
  - Evidence: 1 `maia-read` test, 10 frontend tests; a headless run (39 checks) over every action of
    the three pages; the exact requests sent to a throwaway server (10 checks: the note's row, tags,
    file written and removed, clips kept and served, a tag renamed keeping its order, a link edited
    keeping its saved page); no overflow at 1440 and 800 px or beside the 380 px drawer; light and dark.
  - Not built: a link's saved page text (`GET /urls/:id/content`) is not shown yet.
- [ ] T14: `Convert Workouts and Exercises` (status:in progress), with the exercise progress
  query and chart. Dependencies: T09
  - Exercises: built 2026-12-09, waiting for the user's review. Layout = round 4 A on the canvas: one list, trained
    exercises first, then "Not trained yet"; the item page has the instructions beside the progress.
    `maia-read`'s `exercises.rs`, `lib/exerciseHistory.ts`, `views/exercises.ts`, `views/exercise.ts`.
    The image filter is gone. New shared parts: `group` and `countNote` on the list page, `datedLine` in `ui/chart.ts`.
  - Evidence: `maia-read`, `maia-ui` and frontend tests; headless run on the real catalogue (3,800 rows):
    search, filters, drawing while scrolling, back, missing and untrained exercises, a failed read; no
    overflow at 1440, 1060 and 800 px, or at 125%.
  - Workouts: built 2026-12-09, waiting for the user's review. Layout D15 (canvas Round 10): the 26-week
    calendar with three figures above the list grouped by week (each week's workouts, volume and kcal); a
    workout's page has time, volume, kcal and sets done, the template it came from, and each exercise's sets
    planned against done. `maia-read`'s `training.rs` (`workouts`, `workout_kcal`, `template_name`) shares
    `done_workouts`, `energy` and `latest_weight` with `overview.rs`; `lib/training.ts`, `views/workouts.ts`,
    `views/workout.ts`, `styles/training.css`. The list page gained `above`, `paged`, `search: false` and
    `opens: false`; `datedLine` gained `around` (quiet dots behind the line).
  - Evidence: `maia-read` tests (done sets, kcal with and without a MET, deleted rows); 12 `lib/training`
    tests; a headless run with sample data: calendar links, template filter with "No template", a missing
    workout, a failed read, no overflow at 1440 and 800 px. On the real database the list read takes 18 ms.
- [ ] T15: `Convert Templates and Weight` (status:in progress, built 2026-12-09, waiting for the user's review).
  Layout D15 (canvas Round 10). Dependencies: T09
  - Templates are read-only, an agreed exception to AC6: the nine template write commands are gone from
    `src-tauri/src/lib.rs` and `api.ts`, with `template_for_push`, `template_of_exercise` and `exercise_of_set`
    in `maia-read`. The list has exercises, sets, repeats (`describeRecurrence`), last done and times done in 12
    weeks (`training::templates`); a template's page shows each set with what was done last time
    (`training::last_times`).
  - Weight: figures (7-day average, 30 days, since the top, height), the chart of weigh-ins and the 7-day
    average over 3 months, 1 year or all, then the weigh-ins 20 per page. `training::body_metrics` leaves out
    deleted rows and has no 500-row limit (`nutrition::body_metrics` is gone).
  - Evidence: as T14's, plus paging (Previous disabled on page 1, Next keeps focus), the range switch, and the
    real database (9 templates, 22 weigh-ins). Not yet tried in the real window.
- [ ] T24: `Number the pages and choose how many rows` (status:in progress, built 2026-12-09, waiting for the user's review). D17 in
  `ui/pager.ts`: `pagerHtml` (under the table), `pagerTopHtml` (beside the count), `wirePager` (buttons, the page
  box, arrow keys, the size select, focus kept); `pageNumbers`, `setPageSize` and a remembered `size` per list in
  `ui/listState.ts`. Used by `listPage` (paged unless `paged: false`), `queuePage`, Transactions and the tables on
  the ingredient and store pages. A list page's filter without an "all" choice (`all` left out) always has one
  chosen and counts that list. `receiptProgress`'s unused pager is gone. Dependencies: T04
  - Evidence: 7 pager tests; headless on the real data: Exercises (3,800) in 190 pages, top Next, the page box
    (Enter, past the end), the arrow keys, 50 a page kept after leaving; Transactions (925), Workouts, Weight,
    Receipts in pages; "continued" headings; no overflow at 1440, 1060 and 800 px.
- [ ] T16: `Convert Meals and Recipes` (status:in progress, built 2026-12-09, waiting for the user's review). Layout D18 (canvas
  Round 11). Dependencies: T09, T24
  - Built: `maia-read`'s `food.rs` (every meal with each food's cost, recipes with their cost, last eaten and 30 days
    eaten, month prices looked up once per call); commands `list_meal_costs`, `list_recipes`; `lib/food.ts`
    (days, the usual day, weekly spend, "≥" costs); `views/{meals,meal,foods,food,foodData}.ts`, `styles/food.css`.
    The recipe editor is the item page's form; archiving and restoring stay. `mealCostEstimate`,
    `foodSpendRollup` and `listMeals` are unused now: left for T22.
  - Evidence: 3 Rust and 9 frontend tests; on a copy of the real database 152 meals read in 0.12 s; headless run on
    that data with sample prices: paging, the period filter, a meal's page, the recipe form (remove, pick, change,
    save, a new one refused without ingredients), archive notice and restore; no overflow at 1440, 1060 and 800 px.
    Not yet tried in the real window.
- [ ] T17: `Convert Ingredients, Prices and Stores` (status:in progress, built 2026-12-09, waiting for the user's review). Layout D18.
  Dependencies: T09, T24
  - Built: `food::period_prices` and `food::grams_eaten` (commands `period_prices`, `ingredient_grams_eaten`);
    `update_ingredient` takes the same ten fields as a new one and still starts from the stored row, so pictures
    and prices stay; `views/{ingredients,ingredient,priceComparison,stores,store}.ts`. A price is added in its own
    row (a new store can be named there); editing or deleting a price is not possible today and is not added.
    The real database has no prices yet. `nutrientPriceComparison` is unused now: left for T22.
  - Evidence: headless run: filters, paging, the price chart, adding a price (errors under the row, per 100 g
    worked out, a new store made first, Escape), the ingredient form sending every field, the ranking per
    nutrient, a store's receipts in pages and an edit sending only the changed detail; no overflow at 1440,
    1060 and 800 px. Not yet tried in the real window or against a test server.
- [ ] T18: `Convert Transactions and Accounts` (status:in progress, built 2026-12-09, waiting for the user's review), with the all-accounts
  query and chart. Read `statements/account-tree.md` first. Dependencies: T09
  - Built: layout D14 (canvas Round 8). `lib/money.ts` (balances worked back from today's, flows,
    payee names from the bank's wording), `ui/breakdown.ts` (split bar, blocks, flow chart),
    `styles/money.css`. `finance::transactions` returns every transaction (it stopped at 500).
    Kept from before: institutions created and renamed, an account edited with its number and
    institution, opening holdings set and cleared, statements per account, the receipt link,
    `#/transactions/<id>` (now opens the row in its month). The balance chart's day/week/month
    switch became 12 months.
  - Evidence: 11 new tests; a headless run on the real data (925 transactions, 7 accounts):
    periods, filters, search, opening a row by its address, the receipt link, renaming and
    making an institution, editing an account, stating an opening; no overflow at 1440, 1060
    and 800 px or at 125%.
  - Left for T22: `transactionsAtom`, `accountsAtom`, `financeAccountBalance` and
    `finance_account_balance` are unused now.
- [ ] T25: `Order every table by its columns` (status:in progress, built 2026-12-09, waiting for the user's review). D19 in
  `ui/sort.ts`: `sortRows` (blank last, stable, words by their numbers), `sortButton`, `wireSort` for tables drawn
  from data (`listPage` and `queuePage` columns' `sort`, Transactions, the store's receipts, the ingredient's
  prices), and `wireTableSorts`/`sortTables` for tables drawn whole (`data-sorts`, each cell's `data-v`):
  Accounts' institutions, an account's transactions and holdings, an exercise's workouts, a store's prices.
  `queuePage`'s `status` choice. Exchange rates and Simulations wait for T19. Dependencies: T24
  - Evidence: sort tests; headless: Stores, Meals (groups off, day in the time), Transactions, institutions,
    Receipts' status filter and order.
- [ ] T19: `Convert Simulations and Exchange rates` (status:in progress, built 2026-12-09, waiting for the user's review). Dependencies: T09
  - Built: D20 (canvas Round 12, A for both). Exchange rates (`views/fxRates.ts`): one currency at a time (the
    switch hides with one currency), the latest rate both ways, change over 30 days and 12 months, a chart
    (30 days, 12 months, all) with its low and high, then every rate in pages with its change from the rate
    before. **Read-only:** the server is the only writer of rates since `fx-rates-and-firstrade-pdf` (POST
    `/fx-rates` answers 405), so the old "Add a manual rate" had been failing; it and the source filter are
    gone. Simulations (`views/simulations.ts`): the usual month (window 6/12/24 months), one chart of no
    change and every scenario shown, the scenarios as a table with a toggle per line; a scenario is its own
    page (what it changes, figures, chart against no change, a month's spending now and at the end). Edit puts
    the form beside them and they follow what is typed. `lib/simulation.ts` runs the server's projection
    rules on the page (`ui/chart.ts` `pathsChart`).
  - Evidence: `lib/simulation.test.ts` (the server's two hand-worked cases); on a copy of the real database,
    the page's projection equals the server's within 1e-11 (36 months with sets, return and inflation; the
    real scenario at 6 months); create, update and delete with the page's payloads on a test server; headless:
    currency switch, periods, ordering, hiding a line, the window, live recompute, the category rows and their
    errors, create and delete; no overflow at 1440 and 800 px.
  - Seen in the real data: the usual month counts "Transfer" (712) and "Uncategorized" (1,204) as spending,
    so every projection falls. That is the server's baseline, not this page.
  - Left for T22: `simulationsAtom`, `BASELINE_PSEUDO_ID`, `fxRatesAtom`, `seriesColor`, `seriesVariable`,
    `api.projectFinanceScenario`, and `api.createFxRate` with the `create_fx_rate` command, are unused.
- [ ] T20: `Convert Calendar and Goals` (status:todo). Dependencies: T04

For each of T10 and T12–T20:
  - Scope: In: the page's row in "Pages" and its charts. Out: new abilities. One
    commit per page.
  - Done when: the page follows "The standard" and AC6 and AC7 hold for it.
  - Verify: headless check; every create, edit and delete tried on a test server.

T11 is done when the tests and a headless pass over both reviews give the same
result before and after.

### 5. Finish

- [ ] T21: `Fix the desktop entry and window` (status:todo)
  - Scope: In: a real description and category in `Maia.desktop` (now "A Tauri App"
    and empty), a larger first window than 800×600.
  - Dependencies: none
  - Done when: the entry is valid and the app opens at a size that fits a list page.
  - Verify: `desktop-file-validate`; `nix build .#maia-desktop`.
- [ ] T22: `Validate and clean up` (status:todo)
  - Scope: In: remove the old color names, unused styles and helpers, and `ui/demo.ts`; run every
    acceptance check; replace `ui-rebuild/shell-and-screens.md` with a current
    description of the shell, the standard and the palettes; rewrite
    `desktop/README.md`, which still describes browser storage; update `context-map.md`.
  - Dependencies: all
  - Done when: AC1–AC7 and the full validation pass.
  - Verify: the checks above, with their output recorded here.

## Open questions

The agent chat needs its own plan: which model, what it may read, and whether it
may change anything. Nothing here depends on the answers.
