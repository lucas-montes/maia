import { describe, expect, it } from "vitest";
import {
  bodyOf,
  CONDITION_KINDS,
  conditionWords,
  everyWords,
  kindHelp,
  lastRunWords,
  nextTry,
  refusedField,
  rowsOf,
  runState,
  runWhat,
  settingLines,
  settingValue,
  settingWords,
  startedByWords,
  stepTitle,
  tookWords,
  TRIGGER_KINDS,
  triggerWords,
  typedValue,
  usedBy,
  whenSummary,
  type Run,
  type StepInfo,
  type Workflow,
} from "./workflows";

function run(over: Partial<Run>): Run {
  return {
    id: "r",
    workflowId: "w",
    trigger: "event",
    eventFrom: null,
    eventTo: null,
    startedAt: 1_000_000,
    endedAt: 1_003_000,
    state: "done",
    tries: 1,
    summary: { changed: true, events: 1, steps: [] },
    error: null,
    ...over,
  };
}

function workflow(over: Partial<Workflow>): Workflow {
  return {
    id: "w",
    name: "Match a read receipt",
    enabled: true,
    triggers: [],
    conditions: [],
    steps: [],
    settings: {},
    seeded: false,
    createdAt: 0,
    updatedAt: 0,
    lastRun: null,
    ...over,
  };
}

const STEPS: StepInfo[] = [
  {
    name: "match_likeness",
    title: "Match by likeness",
    description: "Suggestions only",
    settingsSchema: {
      type: "object",
      properties: {
        alike: { type: "number", title: "How alike, at least", minimum: 0, maximum: 1 },
        limit: { type: "integer", minimum: 1 },
        quiet: { type: "boolean" },
        stores: { type: "array", items: { type: "string" } },
      },
      required: ["alike"],
    },
  },
];

describe("words", () => {
  it("says each trigger as a sentence", () => {
    expect(triggerWords({ kind: "daily", start: "02:00", end: "06:00" })).toBe("Daily, 02:00–06:00");
    expect(triggerWords({ kind: "daily", start: "02:00", end: "02:00" })).toBe("Daily, all day");
    expect(triggerWords({ kind: "event", kinds: ["receipt.read", "statement.read"] })).toBe("When a receipt's reading ends or a statement's reading ends");
    expect(triggerWords({ kind: "workflow", workflow: "a", changedOnly: true }, { a: "Read what is left" })).toBe("After “Read what is left” finishes, if it changed something");
    expect(triggerWords({ kind: "workflow", workflow: "gone" })).toBe("After “a workflow that is gone” finishes");
    expect([1, 45, 60, 360].map(everyWords)).toEqual(["Every minute", "Every 45 minutes", "Every hour", "Every 6 hours"]);
  });

  it("says each condition, and the list puts the waiting ones after the triggers", () => {
    expect(conditionWords({ kind: "cloudCallsLeft" })).toBe("Cloud calls are left today");
    expect(conditionWords({ kind: "cloudCallsLeft", models: ["gemini"] })).toBe("gemini can still be asked today");
    expect(conditionWords({ kind: "fieldEquals", field: "data.state", value: "settled" })).toBe("data.state is settled");
    expect(whenSummary(workflow({}))).toBe("Only by Run now");
    expect(
      whenSummary(
        workflow({
          triggers: [{ kind: "daily", start: "03:00", end: "05:00" }],
          conditions: [{ kind: "cloudCallsLeft" }, { kind: "notLocked" }],
        }),
      ),
    ).toBe("Daily, 03:00–05:00 · cloud calls are left today");
    expect(stepTitle("match_likeness", STEPS)).toBe("Match by likeness");
    expect(stepTitle("prune_events", STEPS)).toBe("Prune events");
  });

  it("says how a run went, and when a failed one is tried again", () => {
    expect(runState(run({}), 3)).toEqual({ state: "done", words: "Done" });
    const failed = run({ state: "failed", tries: 2, error: "match_likeness: busy", endedAt: 10_000 });
    expect(runState(failed, 3)).toEqual({ state: "failed", words: "Failed, try 2 of 3" });
    expect(nextTry(failed, 3)).toBe(10_000 + 120_000);
    expect(runState({ ...failed, tries: 3 }, 3).words).toBe("Failed, 3 tries");
    expect(nextTry({ ...failed, tries: 3 }, 3)).toBeNull();
    expect(runState(run({ state: "running", endedAt: null }), 3).state).toBe("busy");
    expect(tookWords(run({}))).toBe("3 s");
    expect(tookWords(run({ endedAt: 1_000_000 + 125 * 60_000 }))).toBe("2 h 5 min");
    expect(runWhat(failed)).toBe("match_likeness: busy");
    expect(runWhat(run({ summary: { changed: false, steps: [] } }))).toBe("Changed nothing");
    expect(runWhat(run({ summary: { changed: true, steps: [{ step: "x", changed: true, summary: { linesPriced: 4 } }] } }))).toBe("lines priced: 4");
    expect(lastRunWords(null, 3)).toEqual({ state: null, words: "Never ran", when: "" });
    expect(startedByWords("read")).toBe("Read by hand");
    expect(startedByWords("resume")).toBe("Carried on after a restart");
  });
});

describe("the form", () => {
  it("makes a row of each event kind and joins them back into one trigger", () => {
    const w = workflow({
      triggers: [
        { kind: "event", kinds: ["receipt.read", "statement.read"] },
        { kind: "every", minutes: 360 },
      ],
      conditions: [{ kind: "fieldEquals", field: "data.state", value: "settled" }],
      steps: [{ step: "match_likeness", settings: { alike: 0.8, stores: ["a", "b"] } }],
    });
    const rows = rowsOf(w);
    expect(rows.triggers.map((t) => [t.kind, t.event, t.every, t.unit])).toEqual([
      ["event", "receipt.read", "60", "minutes"],
      ["event", "statement.read", "60", "minutes"],
      ["every", "receipt.read", "6", "hours"],
    ]);
    expect(rows.steps[0].settings).toEqual({ alike: "0.8", stores: "a, b" });
    const built = bodyOf("Match", true, 5, rows, STEPS);
    expect(built).toEqual({
      body: {
        name: "Match",
        enabled: true,
        triggers: [
          { kind: "every", minutes: 360 },
          { kind: "event", kinds: ["receipt.read", "statement.read"] },
        ],
        conditions: [{ kind: "fieldEquals", field: "data.state", value: "settled" }],
        steps: [{ step: "match_likeness", settings: { alike: 0.8, stores: ["a", "b"] } }],
        settings: { maxTries: 5 },
      },
    });
  });

  it("says what is wrong by the field's name", () => {
    const rows = rowsOf(
      workflow({
        triggers: [{ kind: "daily", start: "25:00", end: "6:00" }],
        conditions: [{ kind: "fieldEquals", field: "data..state", value: 1 }],
        steps: [{ step: "match_likeness", settings: { limit: 2.5 } }],
      }),
    );
    expect(bodyOf("x", true, null, rows, STEPS)).toEqual({
      errors: {
        "triggers.0.start": "A time, such as 02:00",
        "conditions.0.field": "A path, such as data.state",
        "steps.0.alike": "Fill this in",
        "steps.0.limit": "Enter a whole number",
      },
    });
    expect(bodyOf("x", true, null, { triggers: [], conditions: [], steps: [] }, STEPS)).toEqual({ errors: { steps: "A workflow needs a step" } });
  });

  it("reads a setting by its schema and a value by what it looks like", () => {
    expect(settingValue({ type: "number", maximum: 1 }, "1,5")).toEqual({ error: "At most 1" });
    expect(settingValue({ type: "boolean" }, "true")).toEqual({ value: true });
    expect(settingValue({ type: "string", enum: ["a"] }, "b")).toEqual({ error: "Choose one" });
    expect(settingValue({ type: "integer" }, " ")).toEqual({});
    expect([typedValue("3"), typedValue("true"), typedValue("settled")]).toEqual([3, true, "settled"]);
  });

  it("finds the field a server's refusal names", () => {
    expect(refusedField("steps[0].settings.limit must be at most 10")).toEqual({ name: "steps.0.limit", words: "Must be at most 10" });
    expect(refusedField("triggers[1].start must be a time, HH:MM")).toEqual({ name: "triggers.1.start", words: "Must be a time, HH:MM" });
    expect(refusedField("triggers[0]: there is no workflow ghost")).toEqual({ name: "triggers.0", words: "There is no workflow ghost" });
    expect(refusedField("a workflow needs a name")).toBeNull();
  });
});

describe("settingWords", () => {
  it("says a choice by its title, a list joined, anything else as it is", () => {
    const strategy = { type: "string", enum: ["s1", "s2"], enumTitles: ["Night", "Cloud"] };
    expect(settingWords(strategy, "s2")).toBe("Cloud");
    expect(settingWords(strategy, "gone")).toBe("gone");
    expect(settingWords(undefined, ["a", "b"])).toBe("a, b");
    expect(settingWords(undefined, 3)).toBe("3");
  });
});

describe("what a workflow can use", () => {
  it("has help for every kind of trigger and condition", () => {
    for (const [kind] of [...TRIGGER_KINDS, ...CONDITION_KINDS]) expect(kindHelp([...TRIGGER_KINDS, ...CONDITION_KINDS], kind)).not.toBe("");
    expect(kindHelp(TRIGGER_KINDS, "nope")).toBe("");
  });

  it("lists a step's settings with what to know", () => {
    const lines = settingLines({
      type: "object",
      properties: {
        strategy: { type: "string", title: "Strategy", enum: ["a", "b"], enumTitles: ["Fast", "Careful"], default: "a" },
        maxProducts: { type: "integer", description: "At most this many a run", minimum: 1, maximum: 500, default: 100 },
        dryRun: { type: "boolean", default: false },
        stores: { type: "array" },
      },
    });
    expect(lines).toEqual([
      { key: "strategy", label: "Strategy", about: "One of: Fast, Careful. Unless set: Fast" },
      { key: "maxProducts", label: "Max Products", about: "At most this many a run. 1 to 500. Unless set: 100" },
      { key: "dryRun", label: "Dry Run", about: "Yes or no. Unless set: no" },
      { key: "stores", label: "Stores", about: "A list, with commas" },
    ]);
    expect(settingLines({ type: "object" })).toEqual([]);
  });

  it("names the workflows that use a step, by name", () => {
    const w = (id: string, name: string, steps: string[]): Workflow =>
      ({ id, name, steps: steps.map((step) => ({ step, settings: {} })) }) as unknown as Workflow;
    const all = [w("1", "Nightly", ["match_rules", "match_model"]), w("2", "Arrival", ["match_rules"]), w("3", "Other", ["prune_runs"])];
    expect(usedBy(all, "match_rules").map((x) => x.name)).toEqual(["Arrival", "Nightly"]);
    expect(usedBy(all, "fetch_fx_rates")).toEqual([]);
  });
});
