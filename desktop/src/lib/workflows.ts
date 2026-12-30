/* Workflows as the server keeps them (`maia_read::workflows`, the server's
   `src/workflows/`): their triggers, conditions and steps in words, a run's
   state, a step's settings as form fields, and the form's rows as the body
   the server takes. */

import { whenWords } from "./history";

export type Trigger =
  | { kind: "daily"; start: string; end: string }
  | { kind: "every"; minutes: number }
  | { kind: "event"; kinds: string[] }
  | { kind: "workflow"; workflow: string; changedOnly?: boolean };

export type Condition =
  | { kind: "window"; start: string; end: string }
  | { kind: "cloudCallsLeft"; models?: string[] }
  | { kind: "fieldEquals"; field: string; value: unknown }
  | { kind: "fieldContains"; field: string; value: unknown }
  | { kind: "notLocked" };

export interface StepCall {
  step: string;
  settings?: Record<string, unknown>;
}

export interface Run {
  id: string;
  workflowId: string;
  trigger: string;
  eventFrom: number | null;
  eventTo: number | null;
  startedAt: number;
  endedAt: number | null;
  state: "running" | "done" | "failed" | "cancelled";
  tries: number;
  summary: { changed?: boolean; events?: number; steps?: { step: string; changed: boolean; summary: unknown }[] } | null;
  error: string | null;
}

export interface Workflow {
  id: string;
  name: string;
  enabled: boolean;
  triggers: Trigger[];
  conditions: Condition[];
  steps: StepCall[];
  settings: { maxTries?: number };
  seeded: boolean;
  createdAt: number;
  updatedAt: number;
  lastRun: Run | null;
}

export interface Page<T> {
  total: number;
  page: number;
  perPage: number;
  rows: T[];
}

export interface RunEvent {
  seq: number;
  id: string;
  at: number;
  kind: string;
  subjectTable: string | null;
  subjectId: string | null;
  subjectLabel: string | null;
  data: Record<string, unknown> | null;
}

export interface RunDetail {
  run: Run;
  workflowName: string;
  maxTries: number | null;
  events: RunEvent[];
}

/** A JSON Schema of a step's settings, the part the server checks. */
export interface Schema {
  type?: string;
  title?: string;
  description?: string;
  properties?: Record<string, Schema>;
  required?: string[];
  enum?: unknown[];
  /** What each of `enum` is called, in its order (a strategy's name). */
  enumTitles?: string[];
  items?: Schema;
  minimum?: number;
  maximum?: number;
  default?: unknown;
}

export interface StepInfo {
  name: string;
  title: string;
  description: string;
  settingsSchema: Schema;
}

/** The seeded workflow that reads what is left in a daily window
 *  (`maia_read::workflows::READ_WHAT_IS_LEFT`). */
export const READ_WHAT_IS_LEFT = "read-what-is-left";

/** Tries of a failing run when the workflow does not say (the engine's). */
export const DEFAULT_TRIES = 3;
/** The wait before the second try; it doubles after each. */
const BACKOFF_MS = 60_000;

/** The events a workflow can start on, as a sentence after "When". */
export const EVENT_KINDS: [kind: string, words: string][] = [
  ["receipt.uploaded", "a receipt is uploaded"],
  ["receipt.read", "a receipt's reading ends"],
  ["receipt.effect", "a receipt is matched"],
  ["receipt.linked", "a receipt is linked to a transaction"],
  ["receipt.unlinked", "a receipt is unlinked"],
  ["receipt.confirmed", "a receipt is confirmed"],
  ["receipt.reopened", "a receipt is reopened"],
  ["receipt.deleted", "a receipt is deleted"],
  ["statement.read", "a statement's reading ends"],
  ["statement.imported", "a statement is imported"],
  ["transaction.added", "a transaction is added"],
  ["product.created", "a product is made"],
  ["product.changed", "a product changes"],
  ["product.linked", "a product is linked to an ingredient"],
  ["product.merged", "a product is merged"],
  ["ingredient.created", "an ingredient is made"],
  ["ingredient.changed", "an ingredient changes"],
  ["file.appeared", "a file appears"],
  ["file.changed", "a file changes"],
  ["suggestion.accepted", "a suggestion is accepted"],
  ["suggestion.rejected", "a suggestion is rejected"],
  ["workflow.finished", "a workflow finishes"],
];

export function eventWords(kind: string): string {
  return EVENT_KINDS.find(([k]) => k === kind)?.[1] ?? kind;
}

const cap = (s: string): string => s.charAt(0).toUpperCase() + s.slice(1);

/** "Every 6 hours", "Every 90 minutes", "Every minute". */
export function everyWords(minutes: number): string {
  if (minutes === 1) return "Every minute";
  if (minutes % 60 === 0) return minutes === 60 ? "Every hour" : `Every ${minutes / 60} hours`;
  return `Every ${minutes} minutes`;
}

/** A trigger as a sentence; `names` gives a workflow's name by id. */
export function triggerWords(t: Trigger, names: Record<string, string> = {}): string {
  switch (t.kind) {
    case "daily":
      return t.start === t.end ? "Daily, all day" : `Daily, ${t.start}–${t.end}`;
    case "every":
      return everyWords(t.minutes);
    case "event":
      return cap(`when ${t.kinds.map(eventWords).join(" or ")}`);
    case "workflow":
      return `After “${names[t.workflow] ?? "a workflow that is gone"}” finishes${t.changedOnly ? ", if it changed something" : ""}`;
  }
}

const shown = (v: unknown): string => (typeof v === "string" ? v : JSON.stringify(v));

export function conditionWords(c: Condition): string {
  switch (c.kind) {
    case "window":
      return `Between ${c.start} and ${c.end}`;
    case "cloudCallsLeft":
      return c.models?.length ? `${c.models.join(", ")} can still be asked today` : "Cloud calls are left today";
    case "fieldEquals":
      return `${c.field} is ${shown(c.value)}`;
    case "fieldContains":
      return `${c.field} holds ${shown(c.value)}`;
    case "notLocked":
      return "The item is not confirmed or locked";
  }
}

/** The list's "When it runs": the triggers, or Run now alone. */
export function whenSummary(w: Workflow, names: Record<string, string> = {}): string {
  const words = w.triggers.map((t) => triggerWords(t, names));
  const only = w.conditions.filter((c) => c.kind === "window" || c.kind === "cloudCallsLeft").map((c) => conditionWords(c).toLowerCase());
  if (!words.length) return "Only by Run now";
  return [words.join("; "), ...only].join(" · ");
}

/** A step's name as people read it. */
export function stepTitle(name: string, steps: StepInfo[]): string {
  return steps.find((s) => s.name === name)?.title || cap(name.replace(/_/g, " "));
}

export function stepsSummary(w: Workflow, steps: StepInfo[]): string {
  return w.steps.map((s) => stepTitle(s.step, steps)).join(", ");
}

export function maxTries(settings: { maxTries?: number } | null | undefined): number {
  return settings?.maxTries ?? DEFAULT_TRIES;
}

/** When a failed run is tried again by itself; null when it is not. */
export function nextTry(run: Run, tries: number): number | null {
  if (run.state !== "failed" || run.tries >= tries || run.endedAt === null) return null;
  return run.endedAt + BACKOFF_MS * 2 ** (Math.max(1, run.tries) - 1);
}

export type RunState = "done" | "failed" | "busy" | "waiting";

/** A run's state, and its word: "Failed, try 2 of 3" while it will be tried again. */
export function runState(run: Run, tries: number): { state: RunState; words: string } {
  switch (run.state) {
    case "running":
      return { state: "busy", words: run.tries > 1 ? `Running, try ${run.tries} of ${tries}` : "Running" };
    case "done":
      return { state: "done", words: "Done" };
    case "cancelled":
      return { state: "waiting", words: "Stopped" };
    case "failed":
      return run.tries < tries
        ? { state: "failed", words: `Failed, try ${run.tries} of ${tries}` }
        : { state: "failed", words: run.tries === 1 ? "Failed" : `Failed, ${run.tries} tries` };
  }
}

/** What started a run, in words. */
export function startedByWords(trigger: string): string {
  return (
    {
      manual: "Run now",
      daily: "The daily window",
      every: "The clock",
      event: "What came in",
      workflow: "Another workflow",
      read: "Read by hand",
      resume: "Carried on after a restart",
    }[trigger] ?? trigger
  );
}

/** "3 s", "2 min", "1 h 5 min"; null while it runs. */
export function tookWords(run: Run): string | null {
  if (run.endedAt === null) return null;
  const s = Math.max(0, Math.round((run.endedAt - run.startedAt) / 1000));
  if (s < 60) return `${s} s`;
  const m = Math.round(s / 60);
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`;
}

/** A step's own summary in words: a sentence it gave, or its figures. */
export function summaryWords(summary: unknown): string {
  if (summary === null || summary === undefined) return "";
  if (typeof summary === "string") return summary;
  if (typeof summary !== "object") return String(summary);
  if (Array.isArray(summary)) return summary.map(summaryWords).filter(Boolean).join("; ");
  const o = summary as Record<string, unknown>;
  if (typeof o.words === "string") return o.words;
  return Object.entries(o)
    .filter(([, v]) => v !== null && v !== undefined && typeof v !== "object")
    .map(([k, v]) => `${k.replace(/([A-Z])/g, " $1").toLowerCase()}: ${v}`)
    .join(", ");
}

/** What a run did, for its row: its error, "Changed nothing", or its steps' words. */
export function runWhat(run: Run): string {
  if (run.state === "running") return "";
  if (run.error) return run.error;
  const steps = run.summary?.steps ?? [];
  const words = steps.map((s) => summaryWords(s.summary)).filter(Boolean);
  if (!run.summary?.changed) return words.length ? words.join("; ") : "Changed nothing";
  return words.length ? words.join("; ") : "Changed something";
}

/** The run's row of the Last run column: its state and when. */
export function lastRunWords(run: Run | null, tries: number, now = Date.now()): { state: RunState | null; words: string; when: string } {
  if (!run) return { state: null, words: "Never ran", when: "" };
  const s = runState(run, tries);
  return { ...s, when: whenWords(run.startedAt, now) };
}

// ---- The form ----

/** A trigger as the form holds it: each field as typed. */
export interface TriggerRow {
  kind: "daily" | "every" | "event" | "workflow";
  start: string;
  end: string;
  every: string;
  unit: "minutes" | "hours";
  event: string;
  workflow: string;
  changedOnly: boolean;
}

export interface ConditionRow {
  kind: Condition["kind"];
  start: string;
  end: string;
  models: string;
  field: string;
  value: string;
}

export interface StepRow {
  step: string;
  /** Each setting as typed. */
  settings: Record<string, string>;
}

export interface Rows {
  triggers: TriggerRow[];
  conditions: ConditionRow[];
  steps: StepRow[];
}

export function newTrigger(kind: TriggerRow["kind"] = "event"): TriggerRow {
  return { kind, start: "02:00", end: "06:00", every: "60", unit: "minutes", event: "receipt.read", workflow: "", changedOnly: true };
}

export function newCondition(kind: ConditionRow["kind"] = "notLocked"): ConditionRow {
  return { kind, start: "02:00", end: "06:00", models: "", field: "data.state", value: "" };
}

const text = (v: unknown): string => (v === undefined || v === null ? "" : typeof v === "string" ? v : JSON.stringify(v));

/** A setting as typed, from its stored value. */
function settingText(v: unknown): string {
  if (Array.isArray(v)) return v.map((x) => text(x)).join(", ");
  return text(v);
}

/** The form's rows for `w`; an event trigger of several kinds is a row each. */
export function rowsOf(w: Pick<Workflow, "triggers" | "conditions" | "steps"> | null): Rows {
  if (!w) return { triggers: [], conditions: [], steps: [] };
  const triggers = w.triggers.flatMap((t): TriggerRow[] => {
    switch (t.kind) {
      case "daily":
        return [{ ...newTrigger("daily"), start: t.start, end: t.end }];
      case "every": {
        const hours = t.minutes % 60 === 0;
        return [{ ...newTrigger("every"), every: String(hours ? t.minutes / 60 : t.minutes), unit: hours ? "hours" : "minutes" }];
      }
      case "event":
        return t.kinds.map((k) => ({ ...newTrigger("event"), event: k }));
      case "workflow":
        return [{ ...newTrigger("workflow"), workflow: t.workflow, changedOnly: Boolean(t.changedOnly) }];
    }
  });
  const conditions = w.conditions.map((c): ConditionRow => {
    const row = newCondition(c.kind);
    if (c.kind === "window") return { ...row, start: c.start, end: c.end };
    if (c.kind === "cloudCallsLeft") return { ...row, models: (c.models ?? []).join(", ") };
    if (c.kind === "fieldEquals" || c.kind === "fieldContains") return { ...row, field: c.field, value: text(c.value) };
    return row;
  });
  const steps = w.steps.map((s) => ({ step: s.step, settings: Object.fromEntries(Object.entries(s.settings ?? {}).map(([k, v]) => [k, settingText(v)])) }));
  return { triggers, conditions, steps };
}

const TIME = /^([01]?\d|2[0-3]):[0-5]\d$/;

/** A value typed for "is": a number, true, false or null as such, else text. */
export function typedValue(raw: string): unknown {
  const t = raw.trim();
  if (/^-?\d+(\.\d+)?$/.test(t)) return Number(t);
  if (t === "true" || t === "false") return t === "true";
  if (t === "null") return null;
  return t;
}

/** A setting's value from its text, by its schema; undefined when left empty. */
export function settingValue(schema: Schema, raw: string): { value?: unknown; error?: string } {
  const t = raw.trim();
  if (!t) return {};
  switch (schema.type) {
    case "integer":
    case "number": {
      const n = Number(t.replace(",", "."));
      if (!Number.isFinite(n) || (schema.type === "integer" && !Number.isInteger(n))) return { error: schema.type === "integer" ? "Enter a whole number" : "Enter a number" };
      if (schema.minimum !== undefined && n < schema.minimum) return { error: `At least ${schema.minimum}` };
      if (schema.maximum !== undefined && n > schema.maximum) return { error: `At most ${schema.maximum}` };
      return { value: n };
    }
    case "boolean":
      return { value: t === "true" };
    case "array":
      return {
        value: t
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean)
          .map((s) => (schema.items?.type === "integer" || schema.items?.type === "number" ? Number(s) : s)),
      };
    default:
      if (schema.enum && !schema.enum.includes(t)) return { error: "Choose one" };
      return { value: t };
  }
}

/** The body the server takes, or what is wrong, by the name of the field
 *  (`triggers.0.start`, `steps.1.limit`). */
export function bodyOf(
  name: string,
  enabled: boolean,
  tries: number | null,
  rows: Rows,
  steps: StepInfo[],
): { body: Record<string, unknown> } | { errors: Record<string, string> } {
  const errors: Record<string, string> = {};
  const triggers: Trigger[] = [];
  const events: string[] = [];
  rows.triggers.forEach((t, i) => {
    if (t.kind === "daily") {
      for (const k of ["start", "end"] as const) if (!TIME.test(t[k].trim())) errors[`triggers.${i}.${k}`] = "A time, such as 02:00";
      triggers.push({ kind: "daily", start: pad(t.start), end: pad(t.end) });
    } else if (t.kind === "every") {
      const n = Number(t.every.trim());
      if (!Number.isInteger(n) || n < 1) errors[`triggers.${i}.every`] = "A whole number, 1 or more";
      triggers.push({ kind: "every", minutes: t.unit === "hours" ? n * 60 : n });
    } else if (t.kind === "event") {
      if (!events.includes(t.event)) events.push(t.event);
    } else {
      if (!t.workflow) errors[`triggers.${i}.workflow`] = "Choose one";
      triggers.push({ kind: "workflow", workflow: t.workflow, changedOnly: t.changedOnly });
    }
  });
  if (events.length) triggers.push({ kind: "event", kinds: events });
  const conditions: Condition[] = rows.conditions.map((c, i) => {
    switch (c.kind) {
      case "window":
        for (const k of ["start", "end"] as const) if (!TIME.test(c[k].trim())) errors[`conditions.${i}.${k}`] = "A time, such as 02:00";
        return { kind: "window", start: pad(c.start), end: pad(c.end) };
      case "cloudCallsLeft": {
        const models = c.models
          .split(",")
          .map((m) => m.trim())
          .filter(Boolean);
        return models.length ? { kind: "cloudCallsLeft", models } : { kind: "cloudCallsLeft" };
      }
      case "fieldEquals":
      case "fieldContains":
        if (!/^[A-Za-z_]\w*(\.\w+)*$/.test(c.field.trim())) errors[`conditions.${i}.field`] = "A path, such as data.state";
        return { kind: c.kind, field: c.field.trim(), value: c.kind === "fieldEquals" ? typedValue(c.value) : c.value.trim() };
      default:
        return { kind: "notLocked" };
    }
  });
  if (!rows.steps.length) errors["steps"] = "A workflow needs a step";
  const calls: StepCall[] = rows.steps.map((s, i) => {
    const schema = steps.find((x) => x.name === s.step)?.settingsSchema;
    const settings: Record<string, unknown> = {};
    for (const [key, prop] of Object.entries(schema?.properties ?? {})) {
      const got = settingValue(prop, s.settings[key] ?? "");
      if (got.error) errors[`steps.${i}.${key}`] = got.error;
      else if (got.value !== undefined) settings[key] = got.value;
      else if (schema?.required?.includes(key)) errors[`steps.${i}.${key}`] = "Fill this in";
    }
    return { step: s.step, settings };
  });
  if (Object.keys(errors).length) return { errors };
  return {
    body: {
      name,
      enabled,
      triggers,
      conditions,
      steps: calls,
      settings: tries === null ? {} : { maxTries: tries },
    },
  };
}

const pad = (time: string): string => {
  const t = time.trim();
  return /^\d:/.test(t) ? `0${t}` : t;
};

/** The field a server's refusal names (`steps[1].settings.limit must be…`
 *  is `steps.1.limit`), with what it says; null when it names none. */
export function refusedField(message: string): { name: string; words: string } | null {
  const m = /^(triggers|conditions|steps)\[(\d+)\](?:\.settings)?(?:\.(\w+))?:? (.+)$/.exec(message.trim());
  if (!m) return null;
  const [, list, i, key, rest] = m;
  const name = key ? `${list}.${i}.${key}` : `${list}.${i}`;
  return { name, words: cap(rest) };
}

/** A setting's value as people read it: an enum's title, a list joined. */
export function settingWords(prop: Schema | undefined, value: unknown): string {
  const i = prop?.enum?.indexOf(value) ?? -1;
  if (i >= 0 && prop?.enumTitles?.[i]) return prop.enumTitles[i];
  if (Array.isArray(value)) return value.join(", ");
  return typeof value === "object" && value !== null ? JSON.stringify(value) : String(value);
}

// ---- What a workflow can use ----

/** Each kind of trigger: its name in the form and what it does. */
export const TRIGGER_KINDS: [kind: TriggerRow["kind"], label: string, help: string][] = [
  ["event", "Something happens", "Runs when one of the server's events happens, such as a receipt being read. A run is given every such event since its last run, up to 200 at a time."],
  ["daily", "Daily, in a window", "Runs once a day, when the window opens, or as soon as the server is up while it is still open. Times are local; the same time twice is the whole day, and a window may cross midnight."],
  ["every", "Every so often", "Runs again that long after its last run by this trigger started; the first time, at once. A server that was down catches up with one run, not one for each missed time."],
  ["workflow", "After another workflow", "Runs when the other workflow's run ends well. A failed run does not start it."],
];

/** Each kind of condition: its name in the form and what it does. */
export const CONDITION_KINDS: [kind: ConditionRow["kind"], label: string, help: string][] = [
  ["notLocked", "The item is not confirmed or locked", "About the events: one whose receipt is confirmed, or whose reading is locked, is passed over."],
  ["window", "Between two times", "The run waits until the time is between these two, local time; what came in waits with it."],
  ["cloudCallsLeft", "Cloud calls are left today", "The run waits until the day's cloud limits let one of these models be asked again (midnight). It holds when none of them is a cloud model."],
  ["fieldEquals", "A field is", "About the events: one whose field is not exactly this value is passed over."],
  ["fieldContains", "A field holds", "About the events: one whose field (a text or a list) does not hold this value is passed over."],
];

/** The help line of a trigger or condition kind. */
export function kindHelp(kinds: [string, string, string][], kind: string): string {
  return kinds.find(([k]) => k === kind)?.[2] ?? "";
}

/** What each part of a workflow means, under its heading. */
export const PART_HELP = {
  when: "It runs when any one of these happens. Run now, on its page, runs it at once whatever these say.",
  onlyIf:
    "Every condition must hold. Those about the events pass over the events that fail them; the others make the run wait, with what came in, until they hold. Run now does not look at them.",
  then: "The steps run in order, each once the one before has ended. When one fails, the run stops; it is tried again from the first step with the same events, so a step may run twice for the same thing.",
  field: "A dotted path into the event: kind, subjectTable, subjectId, actorKind, or a key under data, such as data.state. History › What happened shows events with their fields.",
  value: "Text; a number, true, false or null is compared as one.",
} as const;

/** A step's settings as the reference lists them: label, and what to know. */
export function settingLines(schema: Schema): { key: string; label: string; about: string }[] {
  return Object.entries(schema.properties ?? {}).map(([key, p]) => {
    const label = p.title ?? key.replace(/([A-Z])/g, " $1").replace(/_/g, " ").replace(/^./, (c) => c.toUpperCase());
    const choices = p.enum ? `One of: ${p.enum.map((v, i) => p.enumTitles?.[i] ?? String(v)).join(", ")}` : "";
    const range = p.minimum !== undefined && p.maximum !== undefined ? `${p.minimum} to ${p.maximum}` : p.minimum !== undefined ? `${p.minimum} or more` : "";
    const kind = p.type === "boolean" ? "Yes or no" : p.type === "array" ? "A list, with commas" : "";
    const fallback = p.default !== undefined ? `Unless set: ${p.type === "boolean" ? (p.default ? "yes" : "no") : settingWords(p, p.default)}` : "";
    const about = [p.description, kind, choices, range, fallback].filter(Boolean).join(". ");
    return { key, label, about };
  });
}

/** The workflows that use [step], by name. */
export function usedBy(workflows: Workflow[], step: string): Workflow[] {
  return workflows.filter((w) => w.steps.some((s) => s.step === step)).sort((a, b) => a.name.localeCompare(b.name));
}
