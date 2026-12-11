# Maia — Context Map

| Area | File | Description |
|------|------|-------------|
| Overview | [overview.md](overview.md) | Project overview and design principles |
| Architecture | [architecture.md](architecture.md) | App shell layout, navigation, routing, database, data sync |
| Glossary | [glossary.md](glossary.md) | Domain terminology |
| Patterns | [patterns.md](patterns.md) | Placeholder — reserved for recurring implementation patterns; nothing recorded yet |

## Domain context
| Area | File | Description |
|------|------|-------------|
| Database | [database/schema.md](database/schema.md) | Full schema: tables, columns, types, generated code, and the migration history up to the current version |
| UI | [ui/design-system.md](ui/design-system.md) | Design system: tokens, tuned light+dark themes, `MaiaColors`, `DateFormats`, shared widgets (incl. `EmptyState`), `lib/src/ui/` layout |
| Diet | [diet/ingredient-crud.md](diet/ingredient-crud.md) | Ingredient CRUD: repository, providers, screens, soft-archive semantics |
| Diet | [diet/food-crud.md](diet/food-crud.md) | Food CRUD: the `meal → food → ingredient` layer, per-100g resolution, repository, providers, screens |
| Diet | [diet/meal-crud.md](diet/meal-crud.md) | Meal CRUD: repository, providers, screens |
| Exercise | [exercise/exercise-crud.md](exercise/exercise-crud.md) | Exercise definition CRUD + catalog: repository, providers, screens, search + filters, the server-synced catalogue, tabbed detail screen |
| Exercise | [exercise/workout-crud.md](exercise/workout-crud.md) | Workout CRUD: repository, providers, screens, workflow, active workout, summary |
| Budget | [budget/money-screens.md](budget/money-screens.md) | Money tab, transaction history (filters, split transfers), account statement, transaction sheet; read-only accounts and transactions |
| Dashboard | [dashboard/dashboard.md](dashboard/dashboard.md) | Dashboard: today strip, nutrition hero, weight trend, workout hero, goals overview, budget mini, welcome hub |
| Body | [body/body-metrics.md](body/body-metrics.md) | Body metrics: weight/height table, model, repository, providers, dashboard card |
| Settings | [settings/settings.md](settings/settings.md) | App settings: theme mode, language, calorie profile (age/gender/activity/body-fat), body-weight goal, task-reminder toggle; shared_preferences storage |
| Notifications | [notifications/notifications.md](notifications/notifications.md) | Active-workout rest timer + ongoing foreground notification + planner task reminders (due-time + 30-min pre-reminder, Settings toggle, tap → Plan) |
| Planner | [planner/planner.md](planner/planner.md) | Daily planner: table, model, repository, providers, screens; optional due date + due time with reminders; recurring series and carry-over |
| Network | [network/network.md](network/network.md) | Decoupled HTTP layer (`ApiClient`/`HttpApiClient`/`MockApiClient` + `apiClientProvider`); no phone-side FX endpoint: rates come from the sync server |
| Performance | [performance.md](performance.md) | Perf guardrails: lazy tab branches (DeferredBranch), memoized workout-form catalog map, bulk history/stats queries, scoped tickers |
| Sync | [sync/sync-contract.md](sync/sync-contract.md) | Data-sync contract (v1 draft + the implemented pull envelope): offline-first delta protocol, entity inventory, LWW conflict policy, device/account bootstrap, batch/idempotency guards |

## Plans

`context/plans/` holds only plans being worked on; there are none open for the phone. A finished
plan is deleted once what it built is described in the files above.

Removed on purpose, so not to be rebuilt by accident:
- **Composite ingredients**: the `ingredient_components` schema (v33) was dropped in v34; recipes
  are `meal → food → ingredient`.
- **Experiments**: schema v37 drops `experiments`, `experiment_checkins` and their junction
  tables. The server still has the tables; nothing reads them.
- **Copy from previous day** (planner): replaced by recurrence and carry-over.
- **The FX auto-refresh setting**: the server fetches rates; the phone's rates are read-only.
