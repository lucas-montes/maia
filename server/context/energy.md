# Energy: BMR, TDEE and the Overview's days

What the desktop's Overview chart reads (`maia_read::energy`), and where the
values it works from come from.

## The profile (schema v31)

- The phone pushes its body settings to `POST /profile`: `{profile: {age,
  ageSetAt, sex, bodyFatPercent, trackBodyFat, activityLevel}}`. It is a
  push-only "Profile" entity in the sync hub, sent with every full sync
  (`mobile/context/sync/sync-contract.md` §11.6). `GET /profile` reads it back.
- One row in `profile` (`id = 1`), replaced whole by each push. A value the
  phone does not have (an unknown sex or activity level, age outside 1–120,
  body fat outside 1–70 %) is a 400 and changes nothing
  (`handlers::push::push_profile`).
- `age_set_at` is when the age was typed on the phone (`settings_age_set_at`).
  The age used on a day is the typed age plus the whole years since then.
- Weight and height are not in it: they come from `body_metrics`.

## The phone's figures, worked out on the server

The server copies the phone's `CalorieCalculator` so the desktop and the phone
show the same TDEE:

| Value | How |
|---|---|
| BMR | Mifflin–St Jeor (10w + 6.25h − 5a, +5 men, −161 women); Katch–McArdle (370 + 21.6 × lean kg) when body fat is tracked and set |
| Weight for BMR | The day's weight trend; before the first weigh-in the latest weight; none at all: 70 kg |
| Fallbacks | As the phone: 170 cm, 30 years, male, activity moderate (1.55). `Basis.assumed` lists which were used |
| TDEE (formula) | BMR × the phone's activity factor: sedentary 1.2, light 1.375, moderate 1.55, active 1.725, very active 1.9 |
| Workout burn | MET × weight × time (`overview::energy`, the phone's `estimateWorkoutEnergy`). Shown on its own lane and in the readout, **never added to TDEE**: the activity factor already covers exercise |

The phone has no computed-from-workouts activity mode; if it gains one
(`ActivityFactorSource`), the server must follow it.

## What a day carries (`energy::Day`)

| Field | Rule |
|---|---|
| `eaten` | Sum of the day's `meal_foods` macros; null when nothing was logged (a gap, never 0) |
| `intakeTrend` | Average calories of the logged days among the last 7, at least 4 of them. Today is not over: its trend is yesterday's window |
| `weightKg` | The day's last weigh-in |
| `weightTrend` | Smoothed weigh-ins: each moves the trend 10 % of the way; carried over days without one; null before the first |
| `bmr`, `tdee` | As above |
| `observedTdee` | Over the 28 days ending on the day (yesterday for today): mean intake of the logged days − trend change × 7,700 kcal/kg ÷ 27. Null unless 21 of the 28 are logged and there is a weigh-in in its first and in its last week |
| `workouts` | Finished workouts (a set with an actual count, time or distance): name, kcal, partial, volume |
| `spent` | Non-draft expenses that day, `amount_base` |

`timeline(conn, from, to, now)` returns every day from `from` to `to`, both
included; with no `from`, from the first day with a meal, a weigh-in or a
workout. It also returns `Basis` (age today, sex, height, activity level and
factor, formula, assumed inputs) for the page to say. Days are the reader's
local days (`now`'s time zone).

## The Overview chart (desktop)

- `get_timeline { from: "YYYY-MM-DD" | null, to }` (Tauri) → `views/dashboard.ts`.
- The range control is the shared one (`ui/range.ts`); the chart is
  `laneChart` (`ui/chart.ts`): lanes stacked on one time axis, each on its own
  scale, top to bottom Energy (eaten bars, trend, TDEE by formula dashed, TDEE
  seen), Macros (% of kcal, stacked), Weight (weigh-ins as dots, trend),
  Training (kcal burned), Spending (base currency).
- Pointing at a day draws one line across every lane and the readout above says
  every visible lane's values for it; otherwise the readout shows the last
  whole day. Lanes can be hidden (kept in `localStorage`).
- Past 92 days the desktop folds days into weeks from Monday (`lib/energy.ts`):
  eaten is the average logged day, trends and weight the week's last values,
  burn and spending summed.
- Under the chart the page says where TDEE comes from (`basisWords`).

## Code

| Part | Where |
|---|---|
| Migration v31 | `server/src/db.rs` |
| Push / pull | `server/src/handlers/push.rs` (`push_profile`), `handlers/read.rs` (`pull_profile`), route in `server.rs` |
| Phone push | `mobile/lib/src/sync/profile_push.dart`, `data_push_service.dart` (`pushProfile`), `sync_all.dart` |
| Reads | `server/read/src/energy.rs` (tests against the real schema) |
| Desktop | `desktop/src-tauri/src/lib.rs` (`get_timeline`), `desktop/src/lib/energy.ts`, `ui/chart.ts` (`laneChart`), `views/dashboard.ts` |

## Known gaps

- With about 3 months of data the observed TDEE has only a few windows, and
  water weight moves it; it is shown as a figure, not a range.
- A 12-month range over 3 months of data draws empty weeks before the first.
