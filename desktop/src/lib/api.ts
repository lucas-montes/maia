import type { NewEvent } from "./eventForm";
import { invoke } from "@tauri-apps/api/core";
import type { Appearance, AppearanceData } from "./appearance";
import type { StrategyChoice } from "./aiSetup";

/**
 * Typed wrappers over every Tauri command the desktop app registers.
 *
 * The contract is frozen (see src-tauri/src/lib.rs `generate_handler!`): these
 * wrappers only rename the payloads, they never change what crosses the bridge.
 * Two response shapes exist on the Rust side — the `{success, data?, error?}`
 * envelope used by the config/notes/receipt/task/url commands, and raw values
 * returned directly by the FitFat-style list commands.
 */

export interface Envelope<T> {
  success: boolean;
  data?: T;
  error?: string;
}

/** One food logged in a meal: a recipe, or an ingredient logged on its own.
 *  Its numbers are as they were when it was logged. */
export interface MealFood {
  id: string;
  foodId: string;
  kind: "recipe" | "ingredient";
  /** The recipe's or the ingredient's id, for a link to it. */
  itemId: string;
  name: string | null;
  amount: number;
  calories: number;
  protein: number;
  carbs: number;
  fat: number;
  /** Null when nothing in it has a price; `costComplete` false when part has none. */
  cost: number | null;
  costComplete: boolean;
}

export interface Meal {
  id: string;
  /** Empty for most meals. */
  name: string | null;
  eatenAt: number;
  foods: MealFood[];
  cost: number | null;
  costComplete: boolean;
}

export interface RecipePart {
  ingredientId: string;
  name: string;
  amount: number;
  cost: number | null;
  /** For this amount; missing when the ingredient is gone. */
  calories?: number;
  protein?: number;
  carbs?: number;
  fat?: number;
}

export interface Recipe {
  id: string;
  name: string;
  createdAt: number;
  archivedAt: number | null;
  cookedWeight: number | null;
  components: RecipePart[];
  /** Per 100 g of the finished dish; null when an ingredient is missing. */
  nutrition: { caloriesPer100g: number; proteinPer100g: number; carbsPer100g: number; fatPer100g: number; totalAmount: number } | null;
  rawWeight: number;
  /** The cooked weight, or the raw one without it. */
  batchWeight: number;
  cost: number | null;
  costPer100g: number | null;
  costComplete: boolean;
  lastEaten: number | null;
  timesEaten30d: number;
  gramsEaten30d: number;
}

export interface IngredientPrice {
  id: string;
  storeId: string;
  price: number;
  currencyCode: string;
  packageGrams: number | null;
  recordedAt: number;
  sourceUrl: string | null;
  /** The receipt it was read from. */
  receiptId?: string | null;
}

/** As `list_ingredients` has it: the per-100 g columns keep their database names. */
export interface Ingredient {
  id: string;
  name: string;
  calories_per100g: number;
  protein_per100g: number;
  carbs_per100g: number;
  fat_per100g: number;
  sodium_per100g: number | null;
  fiber_per100g: number | null;
  sugar_per100g: number | null;
  is_archived: boolean;
  brand: string | null;
  barcode: string | null;
  createdAt: number;
  pictures: { id: string; imagePath: string; sortOrder: number }[];
  /** The latest 100, latest first. */
  prices: IngredientPrice[];
}

/** Filters for `list_fx_rates`; empty strings mean "no filter". */
export interface FxRateFilter {
  code?: string;
  from?: string;
  to?: string;
  source?: "" | "manual" | "auto";
  limit?: number;
  offset?: number;
}

/** One row of the desktop `list_fx_rates` command. */
export interface FxRate {
  code: string;
  baseCode: string;
  rateDate: string;
  rateToBase: number;
  updatedAt: number;
  manual: boolean;
}

export interface FxRatePage {
  items: FxRate[];
  hasMore: boolean;
  base: string;
}

export interface FxRateCode {
  code: string;
  count: number;
  latestDate: string;
}

/** One row of the desktop `list_accounts` command. */
export interface FinanceAccount {
  id: string;
  name: string;
  type: string;
  openingBalance: number;
  note: string | null;
  createdAt: number;
  /** Non-null for accounts a statement import created. */
  source: string | null;
  externalId: string | null;
  /** The root it hangs under: the institution it belongs to. */
  rootId: string | null;
  /** Opening balance plus the net of every transaction touching the account. */
  balance: number;
}

/** One row of the desktop `list_account_roots` command.
 *
 *  Roots are server-only state — the phone neither sees them nor pushes them
 *  — so the desktop reads them from the database rather than over the sync
 *  API. */
export interface FinanceAccountRoot {
  id: string;
  name: string;
  /** What the institution is: bank, broker or neobank. */
  kind: string;
  /** The provider the root's leaves come from; null for a root the user made. */
  source: string | null;
}

/** What a trade bought or sold, as the server stores it: on a staged trade
 *  line (its metadata's `trade`) and on a booked one (the `trades` table). */
export interface TradeDetails {
  side: "buy" | "sell";
  symbol: string;
  quantity: number | null;
  price: number | null;
}

/** What a securities account held of a symbol before its trades, as stated. */
export interface OpeningPosition {
  quantity: number;
  /** The total paid, not a price per share. */
  costBasis: number;
  /** Epoch ms: the holding at the end of this day. */
  asOf: number;
}

/** One holding, derived by the server's code at average cost. `null` money
 *  means unknown: a sale took shares nothing says the cost of. */
export interface Position {
  accountId: string;
  accountName: string;
  /** The instrument held; null for trades none could be resolved for. */
  instrumentId: string | null;
  /** The instrument's ticker, else the trades' own. */
  symbol: string;
  name: string | null;
  isin: string | null;
  currencyCode: string | null;
  quantity: number;
  costBasis: number | null;
  averagePrice: number | null;
  realisedGain: number | null;
  trades: number;
  opening: OpeningPosition | null;
  /** Dividends and other income tied to the instrument at the same
   *  institution, net of tax tied to it, per currency. */
  income: Money[];
}

/** An amount in one currency. */
export interface Money {
  currencyCode: string;
  amount: number;
}

/** One row of the desktop `list_transactions` command. */
export interface FinanceTransaction {
  id: string;
  type: "expense" | "income" | "transfer" | string;
  amount: number;
  currencyCode: string;
  amountBase: number;
  rateUsed: number;
  category: string | null;
  date: number;
  note: string | null;
  receiptId: string | null;
  isDraft: boolean;
  accountId: string | null;
  toAccountId: string | null;
  accountName: string | null;
  toAccountName: string | null;
  /** What the transaction traded, when it is a trade (a transfer between a
   *  broker's cash and securities accounts); `null` for a movement. */
  trade: TradeDetails | null;
}

// ---- Shared record shapes ----

/** A tag as a note carries it. */
export interface NoteTag {
  id: string;
  name: string;
  /** ARGB, as the phone stores it; null when the tag has no color. */
  color: number | null;
}

/** A voice clip recorded on the phone. */
export interface NoteClip {
  id: string;
  durationMs: number;
  createdAt: number;
}

export interface Note {
  id: string;
  title: string;
  /** Markdown. */
  body: string;
  createdAt: number;
  updatedAt: number;
  tags: NoteTag[];
  clips: NoteClip[];
}

/** A row of the Tags page. */
export interface Tag {
  id: string;
  name: string;
  color: number | null;
  sortOrder: number;
  createdAt: number;
  taskCount: number;
  goalCount: number;
  noteCount: number;
}

/** Matches the `receipts` table in `sync_server::db` (v30 schema). */
export interface Receipt {
  id: string;
  localPath: string;
  remotePath: string | null;
  /** 0 local | 1 uploading | 2 uploaded | 3 error | 4 parsing */
  uploadStatus: number;
  parsed: boolean;
  /** OCR result as a JSON *string*, not a nested object. */
  parsedJson: string | null;
  /** Why the last read failed, in short; an earlier reading may still stand. */
  parseError: string | null;
  transactionId: string | null;
  archivedPath: string | null;
  archivedAt: number | null;
  /** Epoch milliseconds. */
  createdAt: number;
  updatedAt: number;
  /** The store the server matched or the user chose. */
  storeId: string | null;
  /** How the store and the transaction were decided: auto, ai or manual. */
  storeSource: string | null;
  linkSource: string | null;
  /** When the user confirmed it, which locks it; null is still to review. */
  confirmedAt: number | null;
  /** The user changed what the model read. */
  corrected: boolean;
  /** The models' usable readings kept for it (JSON answers; no transcripts or merges). */
  readings: number;
}

/** A dropped file the server has not finished reading, as `GET /statements`
 *  lists it under `reading`. Once read, its statements carry `path` as their
 *  `sourcePath`. */
export interface StatementWaitingFile {
  path: string;
  name: string;
  source: string;
  /** When it was dropped, epoch milliseconds. */
  since: number;
  /** A model is at it, rather than the file waiting for its turn. */
  reading?: boolean;
  /** The strategy reading it, and the step it is on, from 1. */
  strategy?: string | null;
  step?: number | null;
  steps?: number | null;
}

/** A file the server could not read, lying in `failed/`, as `GET /statements`
 *  lists it under `failed`. */
export interface StatementFailedFile {
  path: string;
  name: string;
  source: string;
  since: number;
  error: string | null;
}

/** A staged statement section or provider bucket, as `GET /statements` returns it. */
export interface StatementSummary {
  id: string;
  source: string;
  institution: string;
  accountName: string;
  accountNumber: string | null;
  accountId: string | null;
  resolvedAccountName: string | null;
  currencyCode: string;
  periodStart: string | null;
  periodEnd: string | null;
  openingBalance: number | null;
  closingBalance: number | null;
  status: string;
  warnings: string[];
  parseError: string | null;
  createdAt: number;
  updatedAt: number;
  lineCount: number;
  pendingCount: number;
  importedCount: number;
  /** Entries whose import failed. They can be retried, so the review offers
   *  them a checkbox like a pending entry. */
  errorCount: number;
  /** The file the statement was staged from; statements of one dropped file share it. */
  sourcePath?: string | null;
  /** Usable model readings of its PDF; 0 for a CSV. */
  readings?: number;
  /** A model is reading it again now. */
  reading?: boolean;
  duplicateCount?: number;
  /** PDF entries of an action that moves cash, read without an amount. */
  noAmountCount?: number;
}

export interface StatementLine {
  id: string;
  sourceRef: string | null;
  postedAt: number;
  description: string;
  amount: number;
  currencyCode: string;
  balanceAfter: number | null;
  categoryHint: string | null;
  lineKind: string;
  suggestedType: string | null;
  suggestedCategory: string | null;
  metadata: unknown;
  status: string;
  transactionId: string | null;
  importError: string | null;
  duplicateOf: string | null;
}

export interface TransferMatchLine {
  id: string;
  description: string;
  amount: number;
  currencyCode: string;
  postedAt: number;
  status: string;
}

export interface TransferMatch {
  id: string;
  debitLineId: string;
  creditLineId: string;
  transactionId: string | null;
  confidence: number;
  reason: string | null;
  status: string;
  /** The counterpart is included even when it belongs to another statement. */
  debit: TransferMatchLine;
  credit: TransferMatchLine;
  /** Account names of both sides, so a transfer can say what moved where. */
  debitAccountName?: string | null;
  creditAccountName?: string | null;
}

export interface StatementDetail {
  /** The detail endpoint omits the list-only counters; lines carry the counts. */
  statement: Omit<StatementSummary, "lineCount" | "pendingCount" | "importedCount" | "errorCount"> & {
    sourcePath: string | null;
    storedPath: string | null;
    parsed: unknown;
  };
  lines: StatementLine[];
  matches: TransferMatch[];
}

export interface StatementImportLine {
  id: string;
  action?: "import" | "skip";
  type?: "expense" | "income" | "transfer";
  category?: string | null;
  /** Transfer lines: the account on the other side. Omitted means "no
   *  counterpart is known" — the server then books the line as a plain
   *  expense/income instead of pointing it at an invented account. */
  counterpartAccountId?: string | null;
}

/** One statement's decisions, as both `/statements/import` and
 *  `/statements/preview` accept them. */
export interface StatementImportBatchEntry {
  id: string;
  lines: StatementImportLine[];
  autoLink?: boolean;
  /** The institution this statement's entries go under. The server picks the
   *  account inside it; omitted means the institution of the statement's own
   *  source. */
  rootId?: string;
}

/** What an import would do, reported by the import itself. */
export interface ImportPreview {
  statements: { statementId: string; created: number; skipped: number; errors: number }[];
  accounts: PreviewAccount[];
  transfers: PreviewTransfer[];
  duplicates: PreviewDuplicate[];
  informational: PreviewLine[];
  errors: PreviewError[];
  totals: {
    transactions: number;
    skipped: number;
    errors: number;
    accountsToCreate: number;
    accountsReused: number;
    transferPairs: number;
    duplicates: number;
    informational: number;
    files: number;
  };
}

export interface PreviewAccount {
  /** `null` until the account exists: a to-be-created account is described,
   *  not promised an id. */
  accountId: string | null;
  name: string;
  accountType: string;
  source: string;
  externalId: string | null;
  /** The institution the account goes under. */
  institution: string;
  /** Whether the import would create that institution. */
  institutionIsNew: boolean;
  resolution: "existing" | "willCreate" | "untouched";
  statementIds: string[];
  files: string[];
  transactions: number;
  suggestions: { id: string; name: string; accountType: string; reason: string }[];
}

export interface PreviewTransfer {
  matchId: string;
  postedAt: number;
  description: string;
  amount: number;
  currencyCode: string;
  fromAccount: string;
  toAccount: string;
  debitLineId: string;
  creditLineId: string;
}

export interface PreviewDuplicate {
  lineId: string;
  postedAt: number;
  description: string;
  amount: number;
  currencyCode: string;
  /** The file whose copy of the line survives. */
  keptFrom: string | null;
  keptLineId: string | null;
}

export interface PreviewLine {
  lineId: string;
  postedAt: number;
  description: string;
  amount: number;
  currencyCode: string;
}

export interface PreviewError extends PreviewLine {
  error: string;
}

export interface StatementFeedStatus {
  provider: string;
  enabled: boolean;
  environment: string;
  lookbackDays: number;
  credentialsSet: boolean;
  status: string;
  lastSyncedAt: number | null;
  lastAttemptAt: number | null;
  lastError: string | null;
}

/** One saved model, as the Nix module's `services.maia.models.<id>` takes it. */
export interface ModelSettings {
  provider: "gemini" | "openai" | "openrouter";
  baseUrl?: string | null;
  model: string;
  vision?: boolean;
  /** Calls at once; null is the module's default (1 local, 4 remote). */
  maxConcurrent?: number | null;
  requestsPerMinute?: number | null;
}

export type TaskName = "receiptOcr" | "receiptOcrBetter" | "receiptMatching" | "statementExtraction" | "statementExtractionBetter";

/** The running non-secret settings, in the module's option vocabulary. They
 *  are set in the NixOS configuration, never from the app. */
export interface NixSettings {
  port?: number;
  openFirewall?: boolean | null;
  baseCurrency?: string;
  mediaDir?: string;
  notesDir?: string | null;
  archiveDir?: string;
  seedDir?: string | null;
  statementsRoot?: string | null;
  statementsIntakeDir?: string | null;
  trading212?: { enable?: boolean; environment?: "live" | "demo" | string; lookbackDays?: number };
  models?: Record<string, ModelSettings>;
}

/** What `read_settings` returns. */
export interface SettingsData {
  /** The hand-edited file the secrets are in. */
  secretsFile: string;
  /** The rendered /etc/maia/config.json. */
  effective: NixSettings & { dataDir?: string | null; database?: string };
  secrets: SecretFlags;
}

/** Which secrets are set. Values never cross the bridge. */
export interface SecretFlags {
  syncApiKey: boolean;
  models: Record<string, boolean>;
  trading212Key: boolean;
  trading212Secret: boolean;
  googleClientId: boolean;
  googleClientSecret: boolean;
  microsoftClientId: boolean;
}

export type MailProvider = "google" | "microsoft";

export interface MailAccount {
  id: string;
  provider: MailProvider;
  address: string;
  /** `reconnect` once the provider refuses the saved sign-in. */
  status: "connected" | "reconnect";
  lastSyncAt: number | null;
  lastError: string | null;
}

export interface MailAccounts {
  accounts: MailAccount[];
  /** Which providers have a client id, so can be connected to. */
  ready: Record<MailProvider, boolean>;
}


export interface SavedUrl {
  id: string;
  title: string | null;
  url: string;
  source: string | null;
  tags: string;
  is_new: boolean;
  /** Milliseconds; the answer to a save gives it as text. */
  created_at: number | string;
}

/** Row shape of `list_tasks_range` — wide enough to feed `recurrence.ts`'s
 *  `expandRecurrence`/`buildOccurrences`: it carries the recurrence rule,
 *  series id, and all three time-of-day fields. */
export interface CalendarTask {
  id: string;
  date: number;
  title: string;
  done: number;
  taskStatus: number | null;
  dueDate: number | null;
  dueTimeMinutes: number | null;
  startTimeMinutes: number | null;
  endTimeMinutes: number | null;
  notes: string | null;
  /** Raw JSON TEXT column; parse with `parseRecurrence` from `recurrence.ts`. */
  recurrence: string | null;
  seriesId: string | null;
  createdAt: number;
  updatedAt: number;
}

/** One tag attached to a task, as `task_tags` joins it to `tags`. */
export interface TaskTag {
  id: string;
  name: string;
  /** ARGB colour as stored, or null when the tag has none. */
  color: number | null;
}

/** A goal linked to a task through `task_goals`. */
export interface TaskGoal {
  id: string;
  title: string;
  status: string | null;
}

/** A note linked to a task through `task_notes`. */
export interface TaskNoteLink {
  id: string;
  title: string;
}

/** One materialized occurrence of a repeating task (a sibling row sharing
 *  the same `series_id`). */
export interface TaskSeriesEntry {
  id: string;
  date: number;
  done: number;
  taskStatus: number | null;
}

/** Everything the database knows about one task — the full `tasks` row plus
 *  the rows that point at it. Returned by `get_task`. */
export interface TaskDetail {
  id: string;
  /** The task's own day (epoch ms, local start-of-day). */
  date: number;
  title: string;
  done: number;
  /** 0 pending, 1 done, 2 cancelled — null on rows written before v25. */
  taskStatus: number | null;
  carryOver: boolean;
  sortOrder: number;
  dueDate: number | null;
  dueTimeMinutes: number | null;
  startTimeMinutes: number | null;
  endTimeMinutes: number | null;
  notes: string | null;
  workoutId: string | null;
  workoutTemplateId: string | null;
  /** Raw JSON TEXT column; parse with `parseRecurrence` from `recurrence.ts`. */
  recurrence: string | null;
  seriesId: string | null;
  createdAt: number;
  updatedAt: number;
  /** Name of the linked workout, when one is linked and not deleted. */
  workoutName: string | null;
  /** Name of the linked workout template, when one is linked. */
  workoutTemplateName: string | null;
  tags: TaskTag[];
  linkedGoals: TaskGoal[];
  linkedNotes: TaskNoteLink[];
  series: TaskSeriesEntry[];
}

/** One workout in the list (maia-read `training::WorkoutRow`). A set is done
 *  once it has an actual count, time or distance. */
export interface WorkoutRow {
  id: string;
  name: string;
  date: number;
  templateId: string | null;
  /** While the template is not deleted. */
  templateName: string | null;
  startedAt: number | null;
  completedAt: number | null;
  exercises: number;
  sets: number;
  setsDone: number;
  volumeKg: number;
  meters: number;
  cardioMinutes: number;
  /** Null when some of it can't be estimated, or nothing was done. */
  kcal: number | null;
}

export interface ExerciseSet {
  id: string;
  setNumber: number;
  reps: number | null;
  weightKg: number | null;
  restSeconds: number | null;
  actualReps: number | null;
  actualWeightKg: number | null;
  actualRestSeconds: number | null;
  durationMinutes: number | null;
  distanceMeters: number | null;
  actualDurationMinutes: number | null;
  actualDistanceMeters: number | null;
  notes: string | null;
  completedAt: number | null;
}

export interface WorkoutExercise {
  id: string;
  exerciseId: string;
  exerciseName: string;
  sortOrder: number;
  notes: string | null;
  sets: ExerciseSet[];
}

export interface WorkoutDetail {
  id: string;
  name: string;
  date: number;
  startedAt: number | null;
  completedAt: number | null;
  notes: string | null;
  routineId: string | null;
  templateId: string | null;
  createdAt: number;
  updatedAt: number;
  exercises: WorkoutExercise[];
  /** What it burned, as in its list row. */
  kcal: number | null;
  /** While the template is not deleted. */
  templateName: string | null;
}

export type GoalStatus = "planned" | "active" | "done" | "aborted";

/** A goal as `maia-read`'s `tasks::goals` lists it. Made and changed on the phone. */
export interface Goal {
  id: string;
  title: string;
  description: string | null;
  startDate: number;
  endDate: number | null;
  status: GoalStatus | string;
  /** none: no measurable target; numeric: reach `targetValue`; boolean: done or not. */
  targetType: "none" | "numeric" | "boolean" | string;
  targetValue: number | null;
  baselineValue: number | null;
  unit: string | null;
  reminderEnabled: boolean;
  reminderTimeMinutes: number;
  createdAt: number;
  updatedAt: number;
  /** The latest value recorded by hand, and when. */
  latestValue: number | null;
  latestAt: number | null;
  /** Linked tasks, and how many of them are done. */
  tasks: number;
  tasksDone: number;
  tags: string[];
}

export interface GoalDetail extends Omit<Goal, "latestValue" | "latestAt" | "tasks" | "tasksDone"> {
  /** Oldest first. */
  entries: { recordedAt: number; value: number; note: string | null }[];
  tasks: { id: string; title: string; date: number; dueDate: number | null; done: number; taskStatus: number | null }[];
  notes: { id: string; title: string }[];
  workouts: { id: string; name: string | null; date: number }[];
}

export interface DashboardCounts {
  tasks: number;
  goals: number;
  receipts: number;
  notes: number;
  urls: number;
  /** What only the user can move along. */
  waiting: { receiptsToCheck: number; receiptsFailed: number; statements: number; suggestions: number };
}

export interface Nutrients {
  calories: number;
  protein: number;
  carbs: number;
  fat: number;
}

/** `maia_read::overview`: days are local, as `YYYY-MM-DD`. */
export interface Overview {
  overdue: { id: string; title: string; day: string }[];
  /** The last run of "Read what is left" (the scheduled reading); null before the first. */
  lastScheduledRun: import("./workflows").Run | null;
}

/** `maia_read::energy`: every day of a range, days local as `YYYY-MM-DD`. */
export interface Timeline {
  /** Both included. */
  from: string;
  to: string;
  today: string;
  basis: EnergyBasis;
  days: TimelineDay[];
}

/** What BMR and TDEE are worked out from: the phone's values, or its fallbacks. */
export interface EnergyBasis {
  /** False until the phone has pushed its profile. */
  fromPhone: boolean;
  age: number;
  sex: string;
  heightCm: number;
  /** The phone's `ActivityLevel` name and multiplier. */
  activityLevel: string;
  activityFactor: number;
  formula: "mifflinStJeor" | "katchMcArdle";
  /** Inputs filled with the phone's fallbacks: "age", "sex", "height", "weight". */
  assumed: string[];
}

export interface TimelineDay {
  day: string;
  /** Null: nothing logged, a gap. */
  eaten: Nutrients | null;
  intakeTrend: number | null;
  weightKg: number | null;
  weightTrend: number | null;
  bmr: number;
  /** BMR × the phone's activity factor; workouts are in that factor. */
  tdee: number;
  observedTdee: number | null;
  workouts: { name: string; kcal: number; partial: boolean; volumeKg: number }[];
  spent: number;
}

export interface SyncInfo {
  port: number;
  localUrl: string;
  lanUrl: string;
  lanIp: string;
  apiKey: string;
  isListening: boolean;
  trading212On: boolean;
  /** When each source last synced; null when the database could not be read. */
  times: { phone: number | null; trading212: { lastAt: number | null; error: string | null }; mail: MailAccount[] } | null;
}

export interface ConfigResult extends Envelope<string> {}

export interface Exercise {
  id: string;
  name: string;
  body_part?: string | null;
  bodyPart?: string | null;
  equipment?: string | null;
  primary_muscle?: string | null;
  primaryMuscle?: string | null;
  secondary_muscle?: string | null;
  secondaryMuscle?: string | null;
  instructions?: string | null;
  tips?: string | null;
  faqs?: string | null;
  image_path?: string | null;
  hasImage?: boolean;
  /** Energy cost in METs; null when the exercise is not rated. */
  met?: number | null;
}

/** A completed set, as it was done. */
export interface DoneSet {
  reps: number | null;
  weightKg: number | null;
  minutes: number | null;
  meters: number | null;
}

/** The completed sets of one exercise in one workout. */
export interface TrainedWorkout {
  id: string;
  name: string;
  date: number;
  sets: DoneSet[];
}

export interface ExerciseRow {
  id: string;
  name: string;
  bodyPart: string | null;
  equipment: string | null;
  primaryMuscle: string | null;
  secondaryMuscle: string | null;
  /** Newest first; empty when it was never trained. */
  workouts: TrainedWorkout[];
}

export interface ExerciseDetail extends ExerciseRow {
  /** JSON lists of strings. */
  instructions: string | null;
  tips: string | null;
  faqs: string | null;
  hasImage: boolean;
  hasVideo: boolean;
}

export interface TemplateExerciseBlock {
  id: string;
  exerciseId: string;
  exerciseName?: string;
  notes?: string | null;
  setNumber?: number;
  sets: TemplateSet[];
}

export interface TemplateSet {
  id: string;
  setNumber: number;
  reps: number | null;
  weightKg: number | null;
  restSeconds: number | null;
  durationMinutes: number | null;
  distanceMeters: number | null;
}

export interface TemplateDetail {
  template: { id: string; name: string; notes?: string | null; recurrence?: string | null };
  exercises: TemplateExerciseBlock[];
  /** By exercise id: its done sets in the newest workout that has any. */
  lastTimes: Record<string, LastTime>;
}

export interface LastTime {
  workoutId: string;
  date: number;
  sets: DoneSet[];
}

/** One template in the list (maia-read `training::TemplateRow`). */
export interface TemplateRow {
  id: string;
  name: string;
  notes: string | null;
  /** JSON; read with `parseRecurrence`. */
  recurrence: string | null;
  /** Exercise names, in order. */
  exercises: string[];
  sets: number;
  lastDone: number | null;
  /** In the last 12 weeks. */
  doneSince: number;
}

export interface BodyMetric {
  id: string;
  date: number;
  weightKg: number | null;
  heightCm: number | null;
}

// ---- Finance scenarios ----

export interface CategoryOverride {
  category: string;
  monthlyAmount: number;
}

/** Matches `finance_scenarios::Assumptions` on the server, which is also the
    literal shape stored in `finance_scenarios.assumptions_json`. */
export interface ScenarioAssumptions {
  horizonMonths: number;
  incomeDeltaMonthly: number;
  categoryOverrides: CategoryOverride[];
  inflationAnnualPct: number;
  investmentReturnAnnualPct: number;
}

export interface FinanceScenario {
  id: string;
  name: string;
  assumptions: ScenarioAssumptions;
  createdAt: number;
  updatedAt: number;
}

export interface FinanceBaseline {
  windowMonths: number;
  monthlyIncome: number;
  categoryMonthly: CategoryOverride[];
  totalMonthlyExpense: number;
  currentNetWorth: number;
}

export interface ProjectionPoint {
  month: number;
  netWorth: number;
  monthlyExpenseTotal: number;
}

export interface ProjectionSummary {
  endingNetWorth: number;
  totalNetSaved: number;
  finalMonthlyExpenseTotal: number;
}

export interface ScenarioProjection {
  baseline: {
    windowMonths: number;
    monthlyIncome: number;
    totalMonthlyExpense: number;
    currentNetWorth: number;
  };
  projection: {
    series: ProjectionPoint[];
    summary: ProjectionSummary;
  };
}

// ---- Envelope-style commands ----

export const api = {
  readAppearance: () => invoke<Envelope<AppearanceData>>("read_appearance"),

  /** Fails, and changes nothing, when the file is managed outside the app. */
  saveAppearance: (appearance: Appearance) =>
    invoke<Envelope<AppearanceData>>("save_appearance", { appearance }),

  readSettings: () => invoke<Envelope<SettingsData>>("read_settings"),


  listNotes: () => invoke<Envelope<Note[]>>("list_notes"),

  readNote: (id: string) => invoke<Envelope<Note>>("read_note", { id }),

  /** Saves through the server, which rewrites the note's file; answers the id. */
  saveNote: (note: { id: string | null; title: string; body: string; tags: { id: string | null; name: string }[] }) =>
    invoke<Envelope<string>>("save_note", note),

  deleteNote: (id: string) => invoke<Envelope<unknown>>("delete_note", { id }),

  /** A voice clip as a data: address. */
  noteClip: (id: string) => invoke<Envelope<string>>("note_clip", { id }),

  /** The note's Markdown file, or null. */
  noteFile: (id: string) => invoke<string | null>("note_file", { id }),

  openNoteFile: (id: string) => invoke<Envelope<null>>("open_note_file", { id }),

  listReceipts: () => invoke<Envelope<Receipt[]>>("list_receipts"),

  /** What the list needs beyond the rows: the reading queue and what is open. */
  receiptProgress: () => invoke<Envelope<ReceiptProgress>>("get_receipt_progress"),

  readReceipt: (id: string) => invoke<Envelope<Receipt>>("read_receipt", { id }),

  readReceiptPicture: (id: string) =>
    invoke<Envelope<{ base64: string; contentType: string }>>("read_receipt_picture", { id }),

  /** Marks a receipt as checked: locks it and files its picture away. */
  confirmReceipt: (id: string) => invoke<Envelope<Receipt>>("confirm_receipt", { id }),

  reopenReceipt: (id: string) => invoke<Envelope<Receipt>>("reopen_receipt", { id }),

  /** Reads a receipt again on the server; the new reading lands asynchronously. */
  /** The receipt's page from the server: reading, store, transaction, lines, effects. */
  getReceiptMatching: (id: string) => invoke<Envelope<MatchingPage>>("get_receipt_matching", { id }),

  /** One action on a receipt's page or a store, answered by the server. */
  matchingRequest: <T = MatchingPage>(method: "GET" | "POST" | "PUT" | "DELETE", path: string, body?: unknown) =>
    invoke<Envelope<T>>("matching_request", { method, path, body: body ?? null }),

  /** Every model's reading of a statement PDF, and which one it is staged from. */
  statementReadings: (id: string) =>
    invoke<Envelope<StatementReadings>>("matching_request", { method: "GET", path: `/statements/${encodeURIComponent(id)}/readings`, body: null }),

  /** Reads a statement PDF again with a strategy, else the one that reads new
   *  statements; the answer lands later. */
  readStatementAgain: (id: string, strategy?: string) =>
    invoke<Envelope<{ statementId: string; reading: boolean }>>("matching_request", {
      method: "POST",
      path: `/statements/${encodeURIComponent(id)}/read`,
      body: strategy ? { strategy } : {},
    }),

  /** Stages a statement again from one reading, or from merged rows. */
  chooseStatementReading: (id: string, choice: { readingId: string } | { transactions: unknown[] }) =>
    invoke<Envelope<{ statementId: string; warnings: string[]; staged: number }>>("matching_request", {
      method: "PUT",
      path: `/statements/${encodeURIComponent(id)}/reading`,
      body: choice,
    }),

  /** Deletes a receipt and its picture, undoing the given effects with it. */
  deleteReceipt: (id: string, undo: string[]) =>
    invoke<Envelope<{ id: string; undone: number; pictureRemoved: boolean }>>("matching_request", {
      method: "POST",
      path: `/receipt-pictures/${encodeURIComponent(id)}/delete`,
      body: { undo },
    }),

  reparseReceipt: (id: string) => invoke<Envelope<Receipt>>("reparse_receipt", { id }),

  /** Reads receipts with a strategy (AI › Strategies), else the
   *  one that reads new receipts. The server reads them step by step, so a
   *  local model loads once; receipts being read or confirmed are refused. */
  readReceipts: (ids: string[], strategy?: string) =>
    invoke<Envelope<{ accepted: string[]; refused: { id: string; error: string }[]; strategy: string }>>("matching_request", {
      method: "POST",
      path: "/receipt-pictures/read",
      body: strategy ? { ids, strategy } : { ids },
    }),

  /** Every reading of a receipt, with what each model read. */
  receiptReadings: (id: string) =>
    invoke<Envelope<{ receiptId: string; readings: ReadingAttempt[] }>>("matching_request", {
      method: "GET",
      path: `/receipt-pictures/${encodeURIComponent(id)}/readings`,
      body: null,
    }),

  /** Each model's health and load. */
  modelHealth: () =>
    invoke<Envelope<{ models: ModelStatus[]; now: number }>>("matching_request", { method: "GET", path: "/models/health", body: null }),

  /** "Try now": forgets a model's cool-down. */
  resetModelHealth: (id: string) =>
    invoke<Envelope<ModelStatus>>("matching_request", {
      method: "POST",
      path: `/models/${encodeURIComponent(id)}/health/reset`,
      body: {},
    }),

  /** One task with everything attached to it: the full row, its tags, the
   *  goals and notes linked to it, and the occurrences of a repeating
   *  series. */
  getTask: (id: string) => invoke<Envelope<TaskDetail>>("get_task", { id }),

  listMailAccounts: () => invoke<Envelope<MailAccounts>>("list_mail_accounts"),

  /** Answers with the sign-in address to open in the browser. */
  connectMailAccount: (provider: MailProvider) => invoke<Envelope<{ url: string }>>("connect_mail_account", { provider }),

  disconnectMailAccount: (id: string) => invoke<Envelope<{ id: string }>>("disconnect_mail_account", { id }),

  /** Creates a calendar event: a task, which the phone gets on its next sync. */
  createEvent: (args: NewEvent) => invoke<Envelope<{ id: string }>>("create_event", { ...args }),

  updateEvent: (id: string, args: NewEvent) => invoke<Envelope<{ id: string }>>("update_event", { id, ...args }),

  deleteEvent: (id: string) => invoke<Envelope<{ id: string }>>("delete_event", { id }),

  /** Tasks for the calendar view: everything due/dated within `[start, end]`
   *  (epoch ms, inclusive), plus every recurring anchor for client-side
   *  expansion — see `lib/recurrence.ts`. */
  listTasksRange: (args: { start: number; end: number }) =>
    invoke<Envelope<CalendarTask[]>>("list_tasks_range", args),

  listGoals: () => invoke<Envelope<Goal[]>>("list_goals"),
  getGoal: (id: string) => invoke<Envelope<GoalDetail>>("get_goal", { id }),

  getCounts: () => invoke<Envelope<DashboardCounts>>("get_counts"),

  getOverview: () => invoke<Envelope<Overview>>("get_overview"),

  /** Every day from `from` (none: the first with data) to `to`, as `YYYY-MM-DD`. */
  getTimeline: (range: { from: string | null; to: string }) => invoke<Envelope<Timeline>>("get_timeline", range),

  listUrls: () => invoke<Envelope<SavedUrl[]>>("list_urls"),

  createUrl: (args: { title: string | null; url: string; source: string; tags: string }) =>
    invoke<Envelope<SavedUrl>>("create_url", args),

  deleteUrl: (id: string) => invoke<Envelope<void>>("delete_url", { id }),

  /** Opening a link does not mark it read; only this does. */
  setUrlRead: (id: string, read: boolean) => invoke<Envelope<SavedUrl>>("set_url_read", { id, read }),

  updateUrl: (args: { id: string; title: string | null; url: string; tags: string }) => invoke<Envelope<SavedUrl>>("update_url", args),

  // ---- Raw-value commands (FitFat style) ----

  syncInfo: () => invoke<SyncInfo>("sync_info"),

  listWorkouts: () => invoke<Envelope<WorkoutRow[]>>("list_workouts"),

  getWorkout: (id: string) => invoke<Envelope<WorkoutDetail>>("get_workout", { id }),

  listTemplates: () => invoke<Envelope<TemplateRow[]>>("list_templates"),

  getTemplate: (id: string) => invoke<Envelope<TemplateDetail>>("get_template", { id }),


  /** The catalogue by name, each exercise with the sets done in it. */
  listTrainedExercises: () => invoke<Envelope<ExerciseRow[]>>("list_trained_exercises"),

  getExercise: (id: string) => invoke<Envelope<ExerciseDetail | null>>("get_exercise", { id }),

  /** The picture as a data URL; null when there is none. */
  exercisePicture: (id: string) => invoke<Envelope<string | null>>("exercise_picture", { id }),

  /** Opens the video in the system's player: the window does not play video. */
  openExerciseVideo: (id: string) => invoke<Envelope<null>>("open_exercise_video", { id }),

  listIngredients: () => invoke<unknown>("list_ingredients"),
  listProductPrices: () => invoke<Envelope<ProductPrices[]>>("list_product_prices"),

  createIngredient: (args: {
    name: string;
    caloriesPer100g: number;
    proteinPer100g: number;
    carbsPer100g: number;
    fatPer100g: number;
    fiberPer100g: number | null;
    sugarPer100g: number | null;
    sodiumPer100g: number | null;
    brand: string | null;
    barcode: string | null;
  }) => invoke<unknown>("create_ingredient", args),

  /** Every field of the form; its pictures and prices stay as they are. */
  updateIngredient: (args: {
    id: string;
    name: string;
    caloriesPer100g: number;
    proteinPer100g: number;
    carbsPer100g: number;
    fatPer100g: number;
    fiberPer100g: number | null;
    sugarPer100g: number | null;
    sodiumPer100g: number | null;
    brand: string | null;
    barcode: string | null;
  }) => invoke<Envelope<{ id: string }>>("update_ingredient", args),

  // ---- Ingredient price tracking (T02/T03/T05/T06) ----

  addIngredientPrice: (args: {
    ingredientId: string;
    storeId: string;
    price: number;
    currencyCode: string;
    packageGrams: number | null;
    recordedAt: number;
    sourceUrl: string | null;
  }) => invoke<unknown>("add_ingredient_price", args),






  createFood: (args: { name: string; components: { ingredientId: string; amount: number }[]; cookedWeight: number }) =>
    invoke<unknown>("create_food", args),

  updateFood: (args: {
    id: string;
    name: string;
    components: { ingredientId: string; amount: number }[];
    cookedWeight: number;
  }) => invoke<unknown>("update_food", args),

  archiveFood: (id: string) => invoke<unknown>("archive_food", { id }),

  restoreFood: (id: string) => invoke<unknown>("restore_food", { id }),

  listStores: () => invoke<unknown>("list_stores"),

  createStore: (args: { name: string }) => invoke<unknown>("create_store", args),


  /** Every meal, latest first, with what each part of it cost. */
  listMealCosts: () => invoke<Envelope<Meal[]>>("list_meal_costs"),

  /** Every recipe with its cost today and when it was last eaten. */
  listRecipes: () => invoke<Envelope<Recipe[]>>("list_recipes"),

  /** Each ingredient's price per 100 g in the base currency, in the period
   *  holding `atMs`: what was paid over what was eaten. */
  periodPrices: (args: { period: "week" | "month" | "year"; atMs: number }) =>
    invoke<Envelope<{ ingredientId: string; pricePer100g: number }[]>>("period_prices", args),

  ingredientGramsEaten: (args: { id: string; sinceMs: number; untilMs: number }) =>
    invoke<Envelope<number>>("ingredient_grams_eaten", args),

  listBodyMetrics: () => invoke<Envelope<BodyMetric[]>>("list_body_metrics"),


  listTags: () => invoke<Envelope<Tag[]>>("list_tags"),

  /** Creates a tag (id null), or renames and recolors one. */
  saveTag: (tag: { id: string | null; name: string; color: number | null }) => invoke<Envelope<string>>("save_tag", tag),

  listAccounts: () => invoke<unknown>("list_accounts"),

  /** The account roots: the institutions the accounts belong under. */
  listAccountRoots: () => invoke<unknown>("list_account_roots"),

  listTransactions: () => invoke<unknown>("list_transactions"),

  /** The deployment's base currency, so finance rows do not show
   *  `500 EUR → 500 base (rate 1)` for entries that never needed converting. */
  getBaseCurrency: () => invoke<Envelope<string>>("get_base_currency"),

  /** One page of FX rate history against the deployment's base currency. */
  listFxRates: (filter: FxRateFilter) => invoke<Envelope<FxRatePage>>("list_fx_rates", { filter }),

  /** Currencies that have rates, with row counts, for the rates filter. */
  listFxRateCodes: () =>
    invoke<Envelope<{ codes: FxRateCode[]; base: string }>>("list_fx_rate_codes"),


  // ---- Insights charts ----






  // ---- Finance scenarios ----

  listFinanceScenarios: () => invoke<Envelope<{ items: FinanceScenario[] }>>("list_finance_scenarios"),

  createFinanceScenario: (args: { name: string; assumptions: ScenarioAssumptions }) =>
    invoke<Envelope<FinanceScenario>>("create_finance_scenario", args),

  updateFinanceScenario: (args: { id: string; name: string; assumptions: ScenarioAssumptions }) =>
    invoke<Envelope<FinanceScenario>>("update_finance_scenario", args),

  deleteFinanceScenario: (id: string) =>
    invoke<Envelope<{ id: string }>>("delete_finance_scenario", { id }),

  getFinanceBaseline: (windowMonths?: number) =>
    invoke<Envelope<FinanceBaseline>>("get_finance_baseline", { windowMonths }),


  // ---- Statements ----

  listStatements: (args: { status?: string; source?: string } = {}) =>
    invoke<Envelope<{ items: StatementSummary[]; reading?: StatementWaitingFile[]; failed?: StatementFailedFile[] }>>("list_statements", args),

  /** Opens a statement's file in the system's own app for it. */
  openStatementFile: (path: string) => invoke<Envelope<null>>("open_statement_file", { path }),

  /** Shows a statement's file in the file manager. */
  revealStatementFile: (path: string) => invoke<Envelope<null>>("reveal_statement_file", { path }),

  /** Sends a file the server could not read back to be read again. */
  retryStatementFile: (path: string) => invoke<Envelope<{ path: string }>>("retry_statement_file", { path }),

  getStatement: (id: string) =>
    invoke<Envelope<StatementDetail>>("get_statement", { id }),

  /** Every statement one dropped file produced, with lines and matches. */
  getStatementFile: (path: string) =>
    invoke<Envelope<{ statements: StatementDetail[] }>>("get_statement_file", { path }),


  /** Imports pending lines of several statements in one server transaction. */
  importStatements: (statements: StatementImportBatchEntry[]) =>
    invoke<Envelope<unknown>>("import_statements", { statements }),

  /** What the identical `importStatements` call would do, without doing it.
   *
   *  The server runs the real import in a transaction and rolls it back, so
   *  what this returns is what the button produces — not a second guess at it. */
  previewStatements: (statements: StatementImportBatchEntry[]) =>
    invoke<Envelope<ImportPreview>>("preview_statements", { statements }),

  /** Soft-deletes several statements in one server transaction. */
  deleteStatements: (ids: string[]) =>
    invoke<Envelope<{ deleted: string[] }>>("delete_statements", { ids }),

  ignoreStatement: (id: string) =>
    invoke<Envelope<unknown>>("ignore_statement", { id }),


  scanStatements: () => invoke<Envelope<unknown>>("scan_statements"),

  /** Drops picked statement files into the dump folder of one source. The
   *  server's watcher stages them; nothing is parsed here. */
  addStatementFiles: (
    source: string,
    files: { name: string; data: string }[],
  ) => invoke<Envelope<string[]>>("add_statement_files", { source, files }),

  /** Saves name/type/note edits for one account (client-wins push; the
   *  server ignores its source/external_id on update). [currentBalance] is
   *  what the account holds today — the command derives the stored opening
   *  balance from it and the ledger's net, and returns that opening. */
  saveAccount: (args: {
    id: string;
    name: string;
    accountType: string;
    currentBalance: number;
    note: string;
  }) => invoke<Envelope<{ saved: boolean; openingBalance: number; net: number }>>(
    "save_account",
    args,
  ),

  /** Sets (or clears, with empty strings) which provider account an account is.
   *
   *  Its own endpoint rather than part of `saveAccount`: the identity columns
   *  are server-only and stay off `/budget-accounts`, the surface the phone
   *  pushes to. A number already taken comes back as a failure naming the
   *  account that holds it. */
  setAccountIdentity: (args: { id: string; source: string; externalId: string }) =>
    invoke<
      Envelope<{
        id: string;
        source: string | null;
        externalId: string | null;
        /** Staged statements of that identity that snapped onto the account. */
        statementsResolved: number;
      }>
    >("set_account_identity", args),

  /** Creates an account root: the institution a set of accounts belongs to.
   *
   *  Its own endpoint rather than part of `/budget-accounts`: roots are
   *  server-only state, and the phone must neither see them nor push them. */
  createAccountRoot: (args: { name: string; kind?: string }) =>
    invoke<Envelope<{ id: string; name: string; kind: string; source: string | null }>>(
      "create_account_root",
      args,
    ),

  /** Renames an account root. */
  renameAccountRoot: (args: { id: string; name: string }) =>
    invoke<Envelope<{ id: string; name: string }>>("rename_account_root", args),

  /** Moves an account under another root.
   *
   *  A leaf can only go under a root of its own source: the tree says which
   *  institution an account belongs to. A refusal names the reason. */
  moveAccountToRoot: (args: { id: string; rootId: string }) =>
    invoke<Envelope<{ id: string; rootId: string }>>("move_account_to_root", args),

  /** Every holding of every securities account, from the booked trades and
   *  the opening positions. Read locally, like the roots. */
  listPositions: () => invoke<Envelope<Position[]>>("list_positions"),

  /** States what a securities account held of a symbol before its trades.
   *  Server-only state, so it goes through the server's endpoint. */
  setOpeningPosition: (args: {
    accountId: string;
    symbol: string;
    quantity: number;
    costBasis: number;
    asOf: number;
  }) => invoke<Envelope<unknown>>("set_opening_position", args),

  /** Forgets a stated opening position. */
  clearOpeningPosition: (args: { accountId: string; symbol: string }) =>
    invoke<Envelope<unknown>>("clear_opening_position", args),

  /** Uploads one or many picked receipt pictures to the server's OCR
   *  endpoint, one request per file, and reports per-file: `id` when the
   *  server accepted it (then parse-polling takes over), else `error`. */
  uploadReceiptFiles: (files: { name: string; data: string }[]) =>
    invoke<Envelope<{ name: string; id: string | null; error: string | null }[]>>(
      "upload_receipt_files",
      { files },
    ),

  /** Asks for a folder and says which pictures it would send; no data when
   *  the picker is cancelled. */
  scanReceiptFolder: () => invoke<Envelope<ReceiptFolderScan>>("scan_receipt_folder"),
  uploadReceiptPath: (path: string) => invoke<Envelope<string>>("upload_receipt_path", { path }),

  listStatementFeeds: () =>
    invoke<Envelope<{ items: StatementFeedStatus[] }>>("list_statement_feeds"),

  syncStatementFeed: (provider: string) =>
    invoke<Envelope<unknown>>("sync_statement_feed", { provider }),
};

/**
 * Unwrap the two response shapes the backend uses. Envelope responses keep
 * their `success` flag so callers can render the error; raw list responses are
 * normalized to an array (they arrive as an array, `{data}`, or `{items}`).
 */
export function unwrapList(res: unknown): any[] {
  const d = (res as { data?: unknown })?.data ?? res;
  if (Array.isArray(d)) return d;
  const items = (d as { items?: unknown; meals?: unknown })?.items ?? (d as { meals?: unknown })?.meals;
  return Array.isArray(items) ? items : [];
}

export function isEnvelopeFailure(res: unknown): string | null {
  const r = res as { success?: boolean; error?: string } | null;
  if (r && r.success === false) return r.error || "unknown error";
  return null;
}

// ---- Receipt matching (server `maia::matching`) ----

/** Who made a decision: a rule, the AI (accepted by the user), or the user. */
export type DecisionSource = "auto" | "ai" | "manual";

export interface StoreDetails {
  id: string;
  name: string;
  brand: string | null;
  legalName: string | null;
  country: string | null;
  taxId: string | null;
  taxIdKind: string | null;
  vatNumber: string | null;
  address: string | null;
  city: string | null;
  postcode: string | null;
  website: string | null;
  detailsSource: string | null;
}

export type StoreRecommendation =
  | { kind: "rename"; storeId: string; current: string; proposed: string }
  | {
      kind: "newStore";
      proposed: string;
      brand: string | null;
      country: string | null;
      taxId: string | null;
      conflictsWith: StoreDetails | null;
    }
  | { kind: "sameStore"; store: StoreDetails };

export interface TransactionCandidate {
  transactionId: string;
  label: string;
  amount: number;
  currencyCode: string;
  date: number;
  accountName: string | null;
  isDraft: boolean;
  exactAmount: boolean;
  passes: boolean;
  merchantMatch: boolean;
  cardMatch: boolean;
  dayGap: number;
  rejected: boolean;
  score: number;
}

export interface MatchingLine {
  line: number;
  name: string;
  kind: string;
  quantity: number | null;
  unit: string | null;
  price: number;
  currency: string;
  matched: { ingredientId: string; ingredientName: string; ingredientPriceId: string | null; source: string } | null;
  candidates: { id: string; name: string; brand: string | null; score: number; learned: boolean }[];
  /** The candidate the server offers for the line's product (`products::likely`): the learned one, or the best at half the printed words. */
  likely?: string | null;
  /** The product the line is, once the receipt has a shop. */
  product?: LineProduct | null;
  /** For a sold line without a product, the shop's products it may be, best first. */
  productCandidates?: ProductCandidate[];
}

export interface ProductCandidate {
  id: string;
  name: string;
  brand: string | null;
  score: number;
  /** How many lines it was seen on. */
  seen: number;
}

/** The product a receipt line is (`maia::matching::catalog`). */
export interface LineProduct {
  id: string;
  name: string;
  category: string | null;
  ingredientId: string | null;
  ingredientName: string | null;
  ignored: boolean;
}

/** One row of `GET /products`: what a shop sells, as its receipts print it. */
export interface ProductRow {
  id: string;
  storeId: string;
  storeName: string;
  name: string;
  brand: string | null;
  barcode: string | null;
  category: string | null;
  /** The package as it reads ("160 g", "6 x 330 ml"), and its parts: the total in g or ml and how many units. */
  package: string | null;
  packageAmount: number | null;
  packageUnit: "g" | "ml" | null;
  packageCount: number | null;
  ingredientId: string | null;
  ingredientName: string | null;
  linkSource: string | null;
  ignored: boolean;
  /** No category yet, or food or drink without an ingredient; never when ignored. */
  open: boolean;
  /** How many receipt lines it was seen on. */
  seen: number;
  lastSeenAt: number | null;
  lastPrice: number | null;
  currency: string | null;
}

/** What a receipt line of a product cost: per 100 g, per litre, or per item when its size is not known. */
export interface LinePrice {
  receiptId: string;
  seenAt: number;
  storeId: string;
  currency: string;
  basis: "per100g" | "perLitre" | "perItem";
  value: number;
}

/** A food product without an ingredient, and its line prices, oldest first. */
export interface ProductPrices {
  id: string;
  name: string;
  brand: string | null;
  category: string | null;
  storeId: string;
  storeName: string;
  prices: LinePrice[];
}

/** A value a product was given, and where it came from. */
export interface ProductFact {
  field: string;
  value: string | null;
  /** receipt, manual, openfoodfacts or ai. */
  source: string;
  /** The receipt id, the Open Food Facts address, or the model. */
  reference: string | null;
  createdAt: number;
}

/** A receipt line a product was seen on. */
export interface ProductSighting {
  receiptId: string;
  line: number;
  printed: string;
  quantity: number | null;
  unit: string | null;
  price: number;
  currency: string;
  seenAt: number;
  confirmed: boolean;
  /** The ingredient the line is priced as, if it is. */
  pricedAs: string | null;
}

/** `GET /products/:id`, and what every change to a product answers. */
export interface ProductPage {
  product: ProductRow;
  facts: ProductFact[];
  sightings: ProductSighting[];
  /** How the shop prints it: normalised names, and `code:<code>`. */
  keys: string[];
  categories: string[];
  /** How many lines a link or a merge priced. */
  priced?: number;
  /** After a barcode lookup: what Open Food Facts says, nutrition included. */
  draft?: { name: string; brand: string | null; barcode: string; caloriesPer100g: number; proteinPer100g: number; carbsPer100g: number; fatPer100g: number };
  openfoodUrl?: string;
}

export interface ReceiptEffect {
  id: string;
  receiptId: string;
  kind: string;
  targetTable: string;
  targetId: string;
  line: number | null;
  before: Record<string, unknown>;
  after: Record<string, unknown>;
  source: string;
  /** The model an accepted AI proposal came from, `"<id> (<model>)"`. */
  model: string | null;
  createdAt: number;
  undoneAt: number | null;
  targetLabel: string | null;
  targetLive: boolean;
}

export interface ReceiptFolderScan {
  folder: string;
  files: string[];
  /** Already a receipt, or twice in the folder. */
  duplicates: number;
  /** Too large for the server, empty or unreadable. */
  unusable: string[];
}

/** Whether a reading adds up (`maia::receipt_checks`). */
export interface ReceiptCheck {
  name: string;
  status: "ok" | "failed" | "skipped";
  detail: string;
}

/** What is wrong with a receipt or open on it (`maia::receipt_issues`); the
 *  words are in `receiptIssues.ts`. */
export interface ReceiptIssue {
  code: string;
  /** Worst first; `info` asks nothing of the user. */
  severity: "blocking" | "fault" | "wrong" | "open" | "info";
  /** What does not agree, or the server's error; may be empty. */
  detail: string;
  /** For `lines`: how many have no product. */
  count?: number;
  /** For `not_read`: the optional fields left empty. */
  fields?: string[];
}

/** Why the last read of a document gave nothing (`reads::ReadFailure`). */
export interface ReadFailure {
  reason: "models" | "no_strategy" | "no_picture" | "no_step" | "resting" | "not_saved" | "other";
  /** One short line, each model with why. */
  summary: string;
  /** With `resting`: when the first of its models is asked again. */
  until?: number;
  attempts: { modelId: string; model: string; failure: string; error: string }[];
}

/** `GET /receipt-pictures/progress`. */
export interface ReceiptProgress {
  /** Being read: since when, and by which model (absent from older servers). */
  reading: { id: string; elapsedMs: number; model?: string | null }[];
  /** Waiting for a turn, next one first. */
  waiting: string[];
  /** The model each waiting receipt waits for, when it waits for one. */
  waitingFor?: Record<string, string>;
  /** By receipt id, for each one that was read; worst first. */
  issues: Record<string, ReceiptIssue[]>;
}

/** One model call made to read a receipt (`maia::receipt_readings`). */
export interface ReadingAttempt {
  id: string;
  runId: string;
  position: number;
  cause: string;
  modelId: string;
  model: string;
  /** `ok`, or why the answer was not used. */
  outcome: string;
  error: string | null;
  durationMs: number;
  inputTokens: number | null;
  outputTokens: number | null;
  createdAt: number;
  checks: ReceiptCheck[] | null;
  /** What it missed when it was read; `ok` rows read since v27. */
  missing?: Completeness | null;
  /** The reading itself; only from `GET /receipt-pictures/:id/readings`. */
  parsed?: Record<string, unknown> | null;
  rawText?: string | null;
}

/** What a reading misses (`maia::receipt_completeness`). Field names are the
 *  reading's keys; `lines` when it has none. */
export interface Completeness {
  missingKey: string[];
  missing: string[];
  failedChecks: string[];
  count: number;
}

/** The strategies a receipt can be read with, and when a reading is incomplete. */
export interface ReadWith {
  minMissing: number;
  strategies: StrategyChoice[];
}

export type ModelState = "ok" | "cooling" | "disabled";

/** Where reading a document stands: the server's state machine (`reads::machine::State`). */
export type ReadState = "queued" | "reading" | "settled" | "needs_review" | "failed" | "locked";

export interface ReadRecord {
  state: ReadState;
  currentReadingId: string | null;
  /** The strategy reading it, or that read it last. */
  strategyId: string | null;
  /** The positions of the strategy's steps done in this read. */
  stepsDone: number[];
  /** Null once a read answered. */
  lastFailure: ReadFailure | null;
  updatedAt: number;
}

/** One model's health and load (`GET /models/health`). Times are epoch ms. */
export interface ModelStatus {
  modelId: string;
  model: string;
  tasks: string[];
  state: ModelState;
  available: boolean;
  failure: string | null;
  lastError: string | null;
  consecutive: number;
  coolingUntil: number | null;
  updatedAt: number;
  inFlight: number;
  maxConcurrent: number;
  requestsPerMinute: number | null;
}

export interface MatchingPage {
  receiptId: string;
  read: boolean;
  /** Which saved model read the receipt image. */
  readBy: string | null;
  confirmedAt?: number | null;
  corrected?: boolean;
  /** The same list `ReceiptProgress.issues` has for it. */
  issues: ReceiptIssue[];
  readings?: ReadingAttempt[];
  /** The strategies it can be read with; absent from older servers. */
  readWith?: ReadWith;
  /** Where reading it stands (`reads::machine`); null for a receipt never sent to be read. */
  readState?: ReadRecord | null;
  store: StoreDetails | null;
  storeSource: string | null;
  recommendations: StoreRecommendation[];
  transactionId: string | null;
  linkSource: string | null;
  transactionCandidates: TransactionCandidate[];
  lines: MatchingLine[];
  effects: ReceiptEffect[];
}

/** One model call made to read a statement PDF (`maia::statement_readings`). */
export interface StatementReading {
  id: string;
  runId: string;
  position: number;
  /** import | reread | escalate */
  cause: string;
  modelId: string;
  model: string;
  outcome: string;
  error: string | null;
  durationMs: number;
  inputTokens: number | null;
  outputTokens: number | null;
  createdAt: number;
  /** What does not add up in it; empty when it reconciles. Null for a failed call. */
  checks: string[] | null;
  /** The model's JSON as it returned it. */
  parsed: unknown;
  rawText?: string | null;
  inputText?: string | null;
}

/** The reading a statement PDF is staged from. */
export interface StatementFinal {
  transactions: Record<string, unknown>[];
  /** A `statement_readings` id, or `merged` once the user fixed it. */
  readingId: string | null;
  /** Who read it: `<id> (<model>)`, or "fixed by you". */
  by: string | null;
  /** The user fixed it: a model's answer is never staged over it. */
  fixed: boolean;
}

/** `GET /statements/:id/readings`. */
export interface StatementReadings {
  statementId: string;
  readings: StatementReading[];
  /** Where reading it stands; null for a PDF never read. */
  state: ReadState | null;
  lastFailure: ReadFailure | null;
  /** The reading the statement is staged from: an id, `merged`, or null. */
  current: string | null;
  header: { periodStart: string | null; periodEnd: string | null; openingCash: number | null; closingCash: number | null } | null;
  /** A model is reading it again now. */
  reading: boolean;
  /** The reading it is staged from, the user's fixes included. */
  final: StatementFinal | null;
  /** The strategies it can be read with. */
  strategies: StrategyChoice[];
}
