# Energy balance and the Overview's time chart

**Status:** not started — the phone's age, sex, body fat and activity level live only in its
SharedPreferences (not synced; `mobile/context/sync/sync-contract.md` leaves preferences out), the
server has no BMR/TDEE, and the Overview has only small fixed charts (14 days of kcal, 12 weeks of
training, one month of spending).

## Change summary
The goal is one chart on the Overview that shows everything over any range, clearly. Three steps:
1. The phone syncs a body profile to the server, as a new resource in a new contract version.
2. `maia-read` gives one series per day for a range: eaten (kcal and macros), its trend, BMR,
   formula TDEE (BMR × the phone's activity factor, the same figure the phone shows), observed
   TDEE, weight and its trend, workouts and their burn, and spending.
3. The Overview's small food, training and spending charts become one time chart with a range
   control: lanes sharing one time axis (canvas round 13, option B, chosen 2026-12-11).

## Success criteria
- [ ] The phone pushes `profile` (age with the date it was set, sex, body fat %, track body fat,
      activity level); the server stores the latest one; `maia-read` reads it.
- [ ] `maia-read::energy` gives, per day: weight and trend weight, BMR (Mifflin–St Jeor, or
      Katch–McArdle when body fat is tracked, like the phone), workout kcal (partial flag kept;
      shown, never added to TDEE), formula TDEE (BMR × the phone's PAL, unset = moderate 1.55,
      like the phone), intake (null when nothing logged), and the 7-day intake trend. It also gives
      an observed TDEE over a trailing 28 days once there is enough data, else null with the reason.
- [ ] `maia-read::timeline(from, to)` returns those rows plus macros and spending per day in one
      call, for the Overview.
- [ ] The Overview chart: presets (30 days, 12 weeks, 12 months, All) and a custom range;
      calories eaten with their trend against TDEE (formula and observed), macros, weight with its
      trend, workouts with their burn, spending; one readout for the day under the pointer (every
      series' value on that day); weeks instead of days past 92 days.
- [ ] Missing data is never zero: unlogged days and days without weigh-ins are gaps, and every
      average says how many days it covers.
- [ ] The Overview keeps the day timeline and what waits for you; the chart replaces the food,
      training and spending charts it makes redundant.

## Constraints and non-goals
- The server stays the only writer. The timeline is a `maia-read` function behind a Tauri command,
  not HTTP.
- One energy model: the server's BMR and formula TDEE are the phone's, from the phone's values
  (same equations, same PAL table, same fallbacks). The PAL already covers exercise, so workout
  kcal are shown on their own lane and never added; the observed TDEE is the check against reality.
- No Explore page, query builder or agent view. Questions grouped by food, hour or weekday are out.
- No targets typed on the desktop.

## Assumptions
- PAL comes from the phone's activity level (`ActivityLevel` in
  `mobile/lib/src/models/activity_level.dart`: 1.2, 1.375, 1.55, 1.725, 1.9; unset = moderate),
  shown next to the figure. If the phone later uses a measured factor (workouts and steps), the
  server follows it.
- Observed TDEE = mean intake over logged days − (trend weight change × 7700 kcal/kg) / days.
  It needs ≥ 21 days in the window, ≥ 80 % of them logged, and weigh-ins at both ends; otherwise
  it is null.
- Weight trend: exponentially smoothed daily weight (10 % per day). Intake trend: the average of
  the logged days among the last 7.
- About 3 months of meals exist, so 12 months and All show the same days for now.

## Task stack (T01..T07)

- [ ] T01: Sync contract — the profile resource (status:open)
  - Goal: a new contract version with `profile` (single row per user, last write wins); mirror it
    in `mobile/context/sync/sync-contract.md` and the FitFat openapi.
  - Boundaries: contract docs only; agreed with the human before T02/T03.
  - Done when: the contract change is reviewed and accepted.

- [ ] T02: Phone pushes the profile (status:open)
  - Goal: settings changes for age, sex, body fat and activity level mark the profile dirty;
    sync pushes it.
  - Boundaries: `mobile/lib/src/settings/`, the sync layer; no UI change.
  - Done when: a Flutter test covers the push payload; a manual sync stores it on a standalone server.
  - Verify: `flutter test` inside `nix develop`.

- [ ] T03: Server stores the profile; `maia-read` reads it (status:open)
  - Goal: a migration for `profile`; the sync handler; `maia-read::profile`.
  - Done when: `cargo test -p maia -p maia-read` cover push, overwrite, and read.

- [ ] T04: `maia-read::energy` (status:open)
  - Goal: per-day energy rows and observed TDEE as above, reusing `training::energy` for workout kcal.
  - Done when: tests cover no profile (BMR null, says why), days without weigh-ins (trend carries),
    unlogged days, partial workout kcal, and the observed-TDEE thresholds.
  - Verify: `cargo test -p maia-read`.

- [ ] T05: `maia-read::timeline` and its Tauri command (status:open)
  - Goal: one call per range: energy rows + macros + spending per day, and weekly rows past 92 days.
  - Done when: tests cover gaps, a range across a DST change, and weekly folding.
  - Verify: `cargo test -p maia-read -p maia-ui`.

- [ ] T06: The Overview chart (status:open)
  - Goal: the layout chosen on the canvas; the shared range control (`ui/range.ts`, as on Meals);
    the readout; the old food, training and spending charts removed from `views/dashboard.ts`.
  - Done when: headless checks with a stubbed `invoke` show each range, gaps, and no profile yet
    (TDEE lines missing with the reason).
  - Verify: `pnpm test`, `pnpm build`, headless chromium at 1440 px, beside a 380 px drawer, 800 px.

- [ ] T07: Validation and cleanup (status:open)
  - Goal: all tests and builds above; standalone server + desktop against a copy of the live DB;
    context updated (`desktop/ui.md` Overview row, a new `energy.md`, the glossary for
    BMR/TDEE/PAL, the mobile sync contract); the decision row; plan deleted.
  - Done when: evidence recorded and no context/code drift.

## Risks / gotchas
- Age stored as a bare number goes stale; send the date it was set so the server can age it, or
  move the phone to a birth year (ask before changing the phone's settings screen).
- The phone's equations and PAL table are copied into Rust; a shared test table (inputs → BMR,
  TDEE) run on both sides keeps them from drifting.
- With 3 months of data, observed TDEE has a handful of windows and water weight dominates. Show
  its likely range, not a single confident number.
- kcal, kg, g and EUR on one chart: never two units on one axis without saying which line is which.
