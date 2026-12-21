import { invoke } from "@tauri-apps/api/core";
import type { Envelope } from "./api";
import type { MenuItem } from "../ui/menu";

/* The AI pages: the server's `/ai/*` routes (models,
   reading strategies, the matching pipeline, field trust, the error log, the
   scheduled reading and the day's cloud limits per service and model), and
   what the page works out from them. The server writes all of it and applies
   a change at once; context/receipts/reading.md. */

/** What a model is used for, as the server names it: reading receipts and
 *  statements (by strategies), matching receipts (a pipeline). */
export type TaskName = "receiptOcr" | "receiptMatching" | "statementExtraction";

export interface Task {
  id: TaskName;
  label: string;
  /** Reads pictures: only vision models, and two-step routes allowed. */
  vision: boolean;
}

export const TASKS: Task[] = [
  { id: "receiptOcr", label: "Read receipts", vision: true },
  { id: "receiptMatching", label: "Match receipts", vision: false },
  { id: "statementExtraction", label: "Read statements", vision: false },
];

/** A pipeline key (`receipt_ocr`) or API name in words. */
export function taskLabel(name: string): string {
  const camel = name.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());
  return TASKS.find((t) => t.id === camel)?.label ?? name;
}

/** What a model did over the error retention window. */
export interface Figures {
  calls: number;
  ok: number;
  withFailedChecks: number;
  cleaned: number;
  averageMs: number | null;
}

export interface AiModel {
  id: string;
  provider: "gemini" | "openai" | "openrouter" | string;
  model: string;
  baseUrl: string | null;
  vision: boolean;
  maxConcurrent: number | null;
  requestsPerMinute: number | null;
  /** Its own calls a day, on top of its service's; null: only the service's. */
  callsPerDay?: number | null;
  enabled: boolean;
  /** The host its calls are counted by, and whether it is local (never counted). */
  service?: string;
  local?: boolean;
  /** `nix`: seeded from Nix; `user`: added here. */
  origin: string;
  keySet: boolean;
  /** API names of the tasks it is used for, in a strategy or a pipeline. */
  tasks: TaskName[];
  figures: Figures;
}

export interface AiModels {
  models: AiModel[];
  secretsFile: string;
  retentionDays: number;
}

export interface Route {
  modelId: string;
  ocrModelId: string | null;
  withPicture: boolean;
}

/** What `POST`/`PATCH /ai/models` takes; `null` clears a field. */
export interface ModelInput {
  id?: string;
  provider?: string;
  model?: string;
  baseUrl?: string | null;
  vision?: boolean;
  maxConcurrent?: number | null;
  requestsPerMinute?: number | null;
  callsPerDay?: number | null;
  enabled?: boolean;
}

/** When a receipt reading is incomplete (`GET/PUT /ai/reading`): an
 *  until-complete strategy reads on past it. */
export interface ReceiptReading {
  /** Missing optional fields and failed checks that make a reading incomplete, 1 to 50. */
  minMissing: number;
}

/** What a strategy reads. */
export type ReadKind = "receipt" | "statement";

/** How a strategy runs its steps. */
export type Logic = "first" | "every" | "untilComplete";

/** Each logic: its name, and what it does. */
export const LOGICS: [Logic, string, string][] = [
  ["first", "First usable answer", "The steps in order; the first usable reading ends it. A resting model is tried last."],
  ["untilComplete", "Until complete", "The steps in order, until a reading misses less than Too much is. Every answer is kept."],
  ["every", "Every step", "Each step reads, and every answer is kept to compare; the current reading takes each field from the model you trust."],
];

export const logicLabel = (l: Logic): string => LOGICS.find(([k]) => k === l)?.[1] ?? l;

/** Named steps and how to run them, chosen when reading (`/ai/strategies`). */
export interface Strategy {
  id: string;
  kind: ReadKind;
  name: string;
  logic: Logic;
  steps: Route[];
  /** Whether a step can be called: its models are on and have their keys. */
  available: boolean;
}

export interface Strategies {
  strategies: Strategy[];
  /** The strategy that reads each new document of a kind. */
  automatic: Record<ReadKind, string | null>;
}

/** What `POST`/`PUT /ai/strategies` take; the kind only when adding. */
export interface StrategyInput {
  kind?: ReadKind;
  name: string;
  logic: Logic;
  steps: Route[];
}

/** A strategy as the receipt and statement pages offer it. */
export interface StrategyChoice {
  id: string;
  name: string;
  logic: Logic;
  available: boolean;
  /** It reads new documents of its kind. */
  automatic: boolean;
  /** Which of its models rest now, in words: "gemini: quota used up, back in 20 min". */
  resting?: string;
}

/** The strategies of a kind, as the reading pages offer them. */
export function strategyChoices(s: Strategies, kind: ReadKind): StrategyChoice[] {
  return s.strategies
    .filter((x) => x.kind === kind)
    .map((x) => ({ id: x.id, name: x.name, logic: x.logic, available: x.available, automatic: s.automatic[kind] === x.id }));
}

/** Read ▾'s lines: each strategy, its logic, the usual one marked (`usual`
 *  says what it does: "reads new receipts"); one that cannot run says why. */
export function strategyMenu(choices: StrategyChoice[], usual: string): MenuItem[] {
  return choices.map((c) => ({
    id: c.id,
    label: c.name,
    detail: c.available ? [logicLabel(c.logic), c.automatic ? usual : "", c.resting ? `resting: ${c.resting}` : ""].filter(Boolean).join(" · ") : "Cannot run: its models are off or have no key",
    disabled: !c.available,
    current: c.automatic,
  }));
}

/** How local models are treated (`GET/PUT /ai/local`). */
export interface LocalModels {
  /** Seconds an idle local model stays loaded, 0 to 3600; 0 never unloads it. */
  unloadAfterSecs: number;
}

/** `maia_read::ai_setup::Schedule`: AI › Scheduled reading. */
export interface Schedule {
  /** The strategy that reads receipts in the window; null reads none. */
  receipt: string | null;
  statement: string | null;
  /** `HH:MM`, local; it may cross midnight; the same for both is all day. */
  start: string;
  end: string;
  /** Scheduled reads of a document that keeps failing, per strategy, 1 to 20. */
  maxTries: number;
}

/** What a run did with one kind (`scheduled_reading::KindSummary`). */
export interface KindSummary {
  strategy: string;
  chosen: number;
  read: number;
  settled: number;
  needsReview: number;
  failed: number;
  refused: number;
  left: number;
}

/** `scheduled_reading::Summary`; `{interrupted: true}` for a run a restart cut short. */
export interface RunSummary {
  receipts?: KindSummary | null;
  statements?: KindSummary | null;
  cloudCalls?: number;
  stopped?: "windowClosed" | "budget" | "resting" | null;
  interrupted?: boolean;
}

export interface ScheduledRun {
  id?: string;
  startedAt: number;
  endedAt: number | null;
  trigger: "window" | "manual" | string;
  summary: RunSummary | null;
}

export interface RunProgress {
  id: string;
  trigger: string;
  startedAt: number;
  kind: ReadKind | null;
  done: number;
  total: number;
}

/** A cloud service's calls today and a day (`limit` null: none; `set`
 *  false: the default of 20), with its models' own. */
export interface ServiceBudget {
  service: string;
  used: number;
  limit: number | null;
  set: boolean;
  models: { id: string; used: number; limit: number | null }[];
}

export interface CloudBudget {
  day: string;
  total: number;
  services: ServiceBudget[];
}

/** `GET /ai/schedule`. */
export interface ScheduleState {
  schedule: Schedule;
  budget: CloudBudget;
  running: RunProgress | null;
  lastRun: ScheduledRun | null;
  now: number;
}

/** A run's summary in words, for the Overview and the runs table. */
export function runWords(run: ScheduledRun): string {
  const s = run.summary;
  if (!run.endedAt) return "Reading now";
  if (!s) return "No summary";
  if (s.interrupted) return "Cut short by a restart";
  const parts: string[] = [];
  for (const [noun, k] of [["receipt", s.receipts], ["statement", s.statements]] as const) {
    if (!k || !k.chosen) continue;
    let line = `${k.read} ${noun}${k.read === 1 ? "" : "s"} read: ${k.settled} settled, ${k.needsReview} to review, ${k.failed} failed`;
    if (k.refused) line += `, ${k.refused} could not start`;
    if (k.left) line += `; ${k.left} left`;
    parts.push(line);
  }
  if (!parts.length) parts.push("Nothing to read");
  if (s.cloudCalls) parts.push(`${s.cloudCalls} cloud call${s.cloudCalls === 1 ? "" : "s"}`);
  if (s.stopped === "budget") parts.push("stopped: the day's cloud limits are reached");
  if (s.stopped === "resting") parts.push("stopped: every model is resting after failing");
  if (s.stopped === "windowClosed") parts.push("stopped: the window closed");
  return parts.join(". ");
}

export interface ErrorRow {
  id: string;
  createdAt: number;
  /** A pipeline key, `receipt_ocr`. */
  task: string;
  modelId: string;
  /** `check`, `cleaned`, or how the call failed (`timeout`, `quota`…). */
  kind: string;
  field: string | null;
  seen: string | null;
  detail: string;
  /** `receipt:<id>`, `statement:<source>`. */
  source: string | null;
  readingId: string | null;
}

export interface ErrorPage {
  total: number;
  page: number;
  perPage: number;
  rows: ErrorRow[];
  failedCalls: number;
  failedChecks: number;
  cleaned: number;
  retentionDays: number;
}

export interface ErrorFilter {
  model?: string;
  task?: string;
  kind?: string;
  field?: string;
  page: number;
  perPage: number;
}

/** One call to the server; a change saved answers nothing (null). */
async function send<T>(method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE", path: string, body?: unknown): Promise<T> {
  const res = await invoke<Envelope<T>>("matching_request", { method, path, body: body ?? null });
  if (!res.success) throw new Error(res.error ?? "the server gave no reason");
  return res.data as T;
}

const enc = encodeURIComponent;

export const aiApi = {
  models: () => send<AiModels>("GET", "/ai/models"),
  addModel: (input: ModelInput) => send<{ id: string }>("POST", "/ai/models", input),
  updateModel: (id: string, input: ModelInput) => send<null>("PATCH", `/ai/models/${enc(id)}`, input),
  deleteModel: (id: string) => send<null>("DELETE", `/ai/models/${enc(id)}`),
  testModel: (id: string) => send<{ ok: boolean; latencyMs: number; error?: string }>("POST", `/ai/models/${enc(id)}/test`, {}),
  pipelines: () => send<{ pipelines: Partial<Record<TaskName, Route[]>> }>("GET", "/ai/pipelines"),
  setPipeline: (task: TaskName, routes: Route[]) => send<null>("PUT", `/ai/pipelines/${task}`, { routes }),
  trust: (task: TaskName) => send<{ fieldGroups: string[]; groups: Record<string, string[]> }>("GET", `/ai/trust/${task}`),
  setTrust: (task: TaskName, groups: Record<string, string[]>) => send<null>("PUT", `/ai/trust/${task}`, { groups }),
  errors: (f: ErrorFilter) => {
    const query = Object.entries({ ...f, page: f.page + 1 })
      .filter(([, v]) => v !== undefined && v !== "")
      .map(([k, v]) => `${k}=${enc(String(v))}`)
      .join("&");
    return send<ErrorPage>("GET", `/ai/errors?${query}`);
  },
  reading: () => send<ReceiptReading>("GET", "/ai/reading"),
  setReading: (r: ReceiptReading) => send<null>("PUT", "/ai/reading", r),
  strategies: () => send<Strategies>("GET", "/ai/strategies"),
  addStrategy: (input: StrategyInput) => send<{ id: string }>("POST", "/ai/strategies", input),
  updateStrategy: (id: string, input: StrategyInput) => send<null>("PUT", `/ai/strategies/${enc(id)}`, input),
  deleteStrategy: (id: string) => send<null>("DELETE", `/ai/strategies/${enc(id)}`),
  setAutomatic: (automatic: Record<ReadKind, string | null>) => send<null>("PUT", "/ai/automatic", automatic),
  local: () => send<LocalModels>("GET", "/ai/local"),
  setLocal: (l: LocalModels) => send<null>("PUT", "/ai/local", l),
  schedule: () => send<ScheduleState>("GET", "/ai/schedule"),
  setSchedule: (s: Schedule) => send<null>("PUT", "/ai/schedule", s),
  setService: (service: string, callsPerDay: number | null) => send<null>("PUT", `/ai/services/${encodeURIComponent(service)}`, { callsPerDay }),
  runNow: () => send<{ id: string }>("POST", "/ai/schedule/run", {}),
  runs: (page: number, perPage: number) => send<{ runs: ScheduledRun[]; total: number }>("GET", `/ai/schedule/runs?page=${page + 1}&perPage=${perPage}`),
  setRetention: (days: number) => send<{ errors: number; receiptAttempts: number; statementAttempts: number }>("PUT", "/ai/errors/retention", { days }),
};

// ---- What the page works out ----

/** The models a route's step may use: every enabled one, or only those that read pictures. */
export function choices(models: AiModel[], pictures: boolean, keep?: string | null): AiModel[] {
  return models.filter((m) => m.id === keep || (m.enabled && (!pictures || m.vision)));
}

/** A route in words: `glm-ocr → gemma4:12b`. */
export function routeWords(r: Route): string {
  return r.ocrModelId ? `${r.ocrModelId} → ${r.modelId}` : r.modelId;
}

/** The models a route calls. */
export const routeModels = (r: Route): string[] => (r.ocrModelId ? [r.ocrModelId, r.modelId] : [r.modelId]);

/** [list] with the item at [from] moved by [by] places; unchanged past either end. */
export function moved<T>(list: T[], from: number, by: number): T[] {
  const to = from + by;
  if (from < 0 || from >= list.length || to < 0 || to >= list.length) return list;
  const out = [...list];
  const [item] = out.splice(from, 1);
  out.splice(to, 0, item);
  return out;
}

const percent = (part: number, whole: number): string => `${Math.round((100 * part) / whole)}%`;

/** A model's figures in words, for a route's row: null with nothing to say. */
export function figureWords(f: Figures | undefined): { words: string; state: "done" | "waiting" | "failed" | "busy" } {
  if (!f || f.calls === 0) return { words: "No readings yet", state: "busy" };
  if (f.ok === 0) return { words: `${f.calls} call${f.calls === 1 ? "" : "s"}, none usable`, state: "failed" };
  const checks = f.withFailedChecks ? `checks failed on ${percent(f.withFailedChecks, f.ok)}` : "checks all passed";
  return { words: `${f.ok} of ${f.calls} usable, ${checks}`, state: f.withFailedChecks * 2 > f.ok ? "waiting" : "done" };
}

/** The share of usable readings with a failed check, or "–". */
export function failedShare(f: Figures): string {
  return f.ok ? percent(f.withFailedChecks, f.ok) : "–";
}

export function seconds(ms: number | null): string {
  if (ms === null) return "–";
  return ms < 10_000 ? `${(ms / 1000).toFixed(1)} s` : `${Math.round(ms / 1000)} s`;
}

/** The groups of fields a merge takes from one model each, in words. */
export const FIELD_GROUPS: { id: string; label: string; fields: string }[] = [
  { id: "shop", label: "Shop", fields: "Merchant, brand, tax and VAT numbers, address, branch, website, phone, loyalty. Checked: tax number, website, VAT number" },
  { id: "date", label: "Date and time", fields: "Checked: reads as a date, not ahead, after 2000" },
  { id: "totals", label: "Totals and payment", fields: "Total, subtotal, currency, payment method, card digits, receipt number. Checked: lines make the total" },
  { id: "vat", label: "VAT", fields: "VAT rows with code, rate, base and amount. Checked: amount is the rate of the base" },
  { id: "lines", label: "Lines and discounts", fields: "Every line and the receipt's discounts. Checked: lines make the total, prices add up" },
];

/** An error's kind in words, and its state color. */
export function kindWords(kind: string): { words: string; state: "waiting" | "failed" | "busy" } {
  if (kind === "check") return { words: "Check failed", state: "waiting" };
  if (kind === "cleaned") return { words: "Value fixed", state: "busy" };
  if (kind === "budget_used") return { words: "Not asked: daily cloud limit reached", state: "waiting" };
  return { words: `Call failed: ${kind.replace(/_/g, " ")}`, state: "failed" };
}

/** The kinds the filter offers: `ai::Failure::as_str` for failed calls. */
export const KINDS: [value: string, words: string][] = [
  ["", "All"],
  ["check", "Check failed"],
  ["cleaned", "Value fixed"],
  ["timeout", "Call failed: timeout"],
  ["quota_exhausted", "Call failed: quota exhausted"],
  ["rate_limited", "Call failed: rate limited"],
  ["network_error", "Call failed: network error"],
  ["api_error", "Call failed: api error"],
  ["empty", "Call failed: empty"],
  ["incomplete", "Call failed: incomplete"],
  ["bad_json", "Call failed: bad json"],
  ["schema_mismatch", "Call failed: schema mismatch"],
  ["budget_used", "Not asked: daily cloud limit reached"],
];

/** Where an error's document is: a receipt's page, or a statement's name. */
export function documentOf(source: string | null): { receipt: string } | { text: string } | null {
  if (!source) return null;
  const [kind, ...rest] = source.split(":");
  const id = rest.join(":");
  if (kind === "receipt" && id) return { receipt: id };
  if (kind === "statement" && id) return { text: id.split("/").pop() ?? id };
  return { text: source };
}
