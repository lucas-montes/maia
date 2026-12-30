import "../styles/workflows.css";
import { formatAddress, goTo } from "../lib/address";
import { el, escapeHtml } from "../lib/dom";
import { changeSentence, itemAddress, whenWords, type HistoryPage } from "../lib/history";
import { toast } from "../lib/overlay";
import {
  bodyOf,
  CONDITION_KINDS,
  conditionWords,
  EVENT_KINDS,
  eventWords,
  kindHelp,
  lastRunWords,
  maxTries,
  newCondition,
  newTrigger,
  nextTry,
  PART_HELP,
  READ_WHAT_IS_LEFT,
  refusedField,
  rowsOf,
  runState,
  runWhat,
  settingLines,
  settingWords,
  startedByWords,
  stepTitle,
  stepsSummary,
  summaryWords,
  tookWords,
  TRIGGER_KINDS,
  triggerWords,
  usedBy,
  whenSummary,
  type ConditionRow,
  type Page,
  type RunDetail,
  type Rows,
  type Run,
  type Schema,
  type StepInfo,
  type TriggerRow,
  type Workflow,
} from "../lib/workflows";
import { showErrors, type Field } from "../ui/form";
import { call, whoHtml } from "../ui/history";
import { mountItemPage } from "../ui/itemPage";
import { mountListPage } from "../ui/listPage";
import { mountCloudCalls } from "./ai/cloudCalls";
import { neighbours } from "../ui/listState";
import { pagerHtml, wirePager } from "../ui/pager";
import { button, emptyList, errorText, problem, section, stateLabel } from "../ui/parts";

/* System › Workflows: the server's background work, each workflow's triggers,
   conditions and steps, and its runs. A workflow is a large item: Edit turns
   its page into the form. A run opens on its own page (`#/workflows/run:<id>`). */

// ---- Reading and sending ----

/** One of the server's workflow routes. */
function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  return call<T>("matching_request", { method, path, body: body ?? null });
}

let knownSteps: StepInfo[] | null = null;

/** The steps the server has; none while it does not answer. */
async function steps(): Promise<StepInfo[]> {
  if (knownSteps) return knownSteps;
  try {
    knownSteps = (await request<{ steps: StepInfo[] }>("GET", "/workflow-steps")).steps;
    return knownSteps;
  } catch {
    return [];
  }
}

async function allWorkflows(): Promise<Workflow[]> {
  return (await call<Page<Workflow>>("list_workflows", { paging: { page: 1, perPage: 500 } })).rows;
}

let names: Record<string, string> = {};
let stepList: StepInfo[] = [];

const runHref = (id: string): string => formatAddress({ view: "workflows", item: `run:${id}` });
const workflowHref = (id: string): string => formatAddress({ view: "workflows", item: id });
/** The page of every trigger, event, condition and step (`#/workflows/steps`). */
const REFERENCE = "steps";
const referenceHref = formatAddress({ view: "workflows", item: REFERENCE });

/** The whole workflow, as `PUT` takes it, with `enabled` changed. */
function sameWith(w: Workflow, enabled: boolean): Record<string, unknown> {
  return { name: w.name, enabled, triggers: w.triggers, conditions: w.conditions, steps: w.steps, settings: w.settings };
}

async function turn(w: Workflow, enabled: boolean): Promise<void> {
  await request("PUT", `/workflows/${encodeURIComponent(w.id)}`, sameWith(w, enabled));
  toast(enabled ? `“${w.name}” is on` : `“${w.name}” is off`, "ok");
}

function lastRunHtml(w: Workflow): string {
  const last = lastRunWords(w.lastRun, maxTries(w.settings));
  if (!last.state) return `<span class="ui-note">${escapeHtml(last.words)}</span>`;
  return `${stateLabel(last.state, last.words)} <span class="ui-note">${escapeHtml(last.when)}</span>`;
}

// ---- The list ----

function mountList(root: HTMLElement): () => void {
  return mountListPage<Workflow>(root, {
    view: "workflows",
    title: "Workflows",
    noun: ["workflow", "workflows"],
    load: async () => {
      const [rows, known] = await Promise.all([allWorkflows(), steps()]);
      names = Object.fromEntries(rows.map((w) => [w.id, w.name]));
      stepList = known;
      return rows;
    },
    id: (w) => w.id,
    columns: [
      { title: "Name", cell: (w) => `${escapeHtml(w.name)}${w.seeded ? ` <span class="ui-note">server's</span>` : ""}`, sort: (w) => w.name.toLowerCase() },
      { title: "When it runs", cell: (w) => `<span class="ui-note">${escapeHtml(whenSummary(w, names))}</span>`, hide: "narrow" },
      { title: "Then", cell: (w) => `<span class="ui-note">${escapeHtml(stepsSummary(w, stepList))}</span>`, hide: "medium" },
      { title: "Last run", cell: lastRunHtml, sort: (w) => w.lastRun?.startedAt ?? 0 },
      { title: "On", cell: (w) => (w.enabled ? "On" : `<span class="ui-note">Off</span>`) },
    ],
    filters: [
      {
        name: "show",
        all: "All",
        options: () => [
          ["on", "On"],
          ["off", "Off"],
          ["failed", "Last run failed"],
        ],
        match: (w, v) => (v === "on" ? w.enabled : v === "off" ? !w.enabled : w.lastRun?.state === "failed"),
      },
    ],
    text: (w) => `${w.name} ${whenSummary(w, names)} ${stepsSummary(w, stepList)}`,
    empty: {
      title: "No workflows yet",
      how: "The server's own come as its background work moves onto workflows. New workflow makes one of your own.",
    },
    above: {
      html: () => `<p class="ui-note">Every kind of trigger, event, condition and step a workflow can use, with their settings and the workflows that use them: <a class="ui-link" href="${escapeHtml(referenceHref)}">What a workflow can use</a>.</p>`,
    },
    create: "New workflow",
    rowButtons: (w) => [{ label: w.enabled ? "Turn off" : "Turn on", action: "toggle" }],
    onRowAction: async (action, w) => {
      if (action === "toggle") await turn(w, !w.enabled).catch((e: unknown) => toast(`Not changed: ${errorText(e)}`, "err"));
    },
  });
}

// ---- A workflow's page ----

/** The runs listed on the workflow page last, for the run page's Previous and Next. */
let runOrder: string[] = [];
const RUN_ROWS = 10;

function sentences(items: string[], empty: string): string {
  if (!items.length) return `<p class="ui-note">${escapeHtml(empty)}</p>`;
  return `<ol class="wf-sentences">${items.map((s) => `<li>${s}</li>`).join("")}</ol>`;
}

function details(w: Workflow): string {
  const tries = maxTries(w.settings);
  const facts = [
    ["Made by", w.seeded ? `The server <span class="ui-note">· can be changed and turned off</span>` : "You"],
    ["On", `<label class="wf-on"><input type="checkbox" data-wf="enabled"${w.enabled ? " checked" : ""} /> ${w.enabled ? "Runs by itself" : "Runs only by Run now"}</label>`],
    ["Last run", lastRunHtml(w)],
    ["When it fails", `Tried ${tries} ${tries === 1 ? "time" : "times"} <span class="ui-note">· after 1, then 2, 4… minutes</span>`],
    ["Runs", `<span data-slot="run-count">–</span>`],
  ]
    .map(([k, v]) => `<dt>${escapeHtml(k)}</dt><dd>${v}</dd>`)
    .join("");
  const when = [...w.triggers.map((t) => escapeHtml(triggerWords(t, names))), `<span class="ui-note">Run now</span>`];
  const onlyIf = w.conditions.map((c) => escapeHtml(conditionWords(c)));
  const then = w.steps.map((s) => {
    const info = stepList.find((x) => x.name === s.step);
    const set = Object.entries(s.settings ?? {})
      .map(([k, v]) => `${info?.settingsSchema.properties?.[k]?.title ?? k}: ${settingWords(info?.settingsSchema.properties?.[k], v)}`)
      .join(", ");
    const note = [info?.description, set].filter(Boolean).join(" · ");
    return `${escapeHtml(stepTitle(s.step, stepList))}${note ? ` <span class="ui-note">${escapeHtml(note)}</span>` : ""}${info ? "" : ` <span class="ui-state ui-state-failed">not on the server</span>`}`;
  });
  return `<div class="wf-page">
    <div class="wf-about">${section("About", `<dl class="ui-facts">${facts}</dl>`)}<p class="ui-note">Run now runs it at once, whatever When and Only if say, with what came in since its last run.</p></div>
    <div class="wf-rest">
      ${section("When", sentences(when, ""))}
      ${section("Only if", sentences(onlyIf, "Nothing more."))}
      ${section("Then", sentences(then, "No steps."))}
      <div data-slot="runs"></div>
      ${w.id === READ_WHAT_IS_LEFT ? section("Cloud calls a day", `<div class="wf-calls" data-slot="cloud-calls"></div>`) : ""}
    </div>
  </div>`;
}

/** The runs section, newest first, a page at a time. */
function mountRuns(holder: HTMLElement, w: Workflow): () => void {
  let closed = false;
  let page = 0;
  let data: Page<Run> | null = null;
  let failure = "";
  const box = holder.querySelector("[data-slot='runs']") as HTMLElement;
  const tries = maxTries(w.settings);
  const draw = (): void => {
    const rows = data?.rows ?? [];
    runOrder = rows.map((r) => `run:${r.id}`);
    const count = holder.querySelector("[data-slot='run-count']");
    if (count && data) count.textContent = data.total.toLocaleString();
    const pages = data ? Math.max(1, Math.ceil(data.total / RUN_ROWS)) : 1;
    const table = rows.length
      ? `<table class="ui-table"><thead><tr><th scope="col">Started</th><th scope="col">Started by</th><th scope="col">State</th><th scope="col">What it did</th><th scope="col" class="ui-number">Took</th></tr></thead><tbody>${rows
          .map((r) => {
            const s = runState(r, tries);
            return `<tr><td><a class="ui-link" href="${escapeHtml(runHref(r.id))}">${escapeHtml(whenWords(r.startedAt))}</a></td><td class="ui-note">${escapeHtml(startedByWords(r.trigger))}</td><td>${stateLabel(s.state, s.words)}</td><td class="wf-what">${escapeHtml(runWhat(r))}</td><td class="ui-number ui-note">${escapeHtml(tookWords(r) ?? "")}</td></tr>`;
          })
          .join("")}</tbody></table>${data ? pagerHtml(page, pages, data.total, RUN_ROWS) : ""}`
      : data
        ? `<p class="ui-note">It has not run yet.</p>`
        : "";
    box.innerHTML = section("Runs", problem(failure) + table);
  };
  const load = async (): Promise<void> => {
    try {
      data = await call<Page<Run>>("list_workflow_runs", { id: w.id, paging: { page: page + 1, perPage: RUN_ROWS } });
      failure = "";
    } catch (e) {
      failure = `Could not load the runs: ${errorText(e)}`;
    }
    if (!closed) draw();
  };
  const unPager = wirePager(box, {
    pages: () => (data ? Math.max(1, Math.ceil(data.total / RUN_ROWS)) : 1),
    turn: (p) => {
      page = p;
      void load();
    },
  });
  void load();
  return () => {
    closed = true;
    unPager();
  };
}

// ---- The form ----

let controlIds = 0;

/** A labelled control of the editor: named for its errors, read by `sync`. */
function control(name: string, label: string, inner: (id: string) => string, hint = ""): string {
  const id = `wf-c${++controlIds}`;
  return `<div class="ui-labelled"><label for="${id}">${escapeHtml(label)}</label>${inner(id)}${hint ? `<span class="ui-note">${escapeHtml(hint)}</span>` : ""}<span class="ui-error" data-error="${escapeHtml(name)}"></span></div>`;
}

function textControl(name: string, label: string, value: string, opts: { width?: string; hint?: string; placeholder?: string } = {}): string {
  return control(
    name,
    label,
    (id) =>
      `<input class="ui-field" type="text" autocomplete="off" id="${id}" name="${escapeHtml(name)}" value="${escapeHtml(value)}"${opts.placeholder ? ` placeholder="${escapeHtml(opts.placeholder)}"` : ""}${opts.width ? ` style="width: ${opts.width}"` : ""} />`,
    opts.hint,
  );
}

function selectControl(name: string, label: string, value: string, options: [string, string][], changes = false): string {
  const list = options.some(([v]) => v === value) || value === "" ? options : [...options, [value, value] as [string, string]];
  return control(
    name,
    label,
    (id) =>
      `<select class="ui-field" id="${id}" name="${escapeHtml(name)}"${changes ? ` data-wf-redraw` : ""}>${list
        .map(([v, w]) => `<option value="${escapeHtml(v)}"${v === value ? " selected" : ""}>${escapeHtml(w)}</option>`)
        .join("")}</select>`,
  );
}

function rowTools(list: string, i: number, last: number, moves = false): string {
  const tools = [
    ...(moves
      ? [button({ label: "Up", action: "wf-up", disabled: i === 0, data: { list, i: String(i) }, hint: "Move up" }), button({ label: "Down", action: "wf-down", disabled: i === last, data: { list, i: String(i) }, hint: "Move down" })]
      : []),
    button({ label: "Remove", action: "wf-remove", data: { list, i: String(i) } }),
  ];
  return `<div class="wf-row-tools">${tools.join("")}</div>`;
}

/** The line under a trigger's or condition's row: what its kind does, then
 *  what to know about its fields. */
function helpLine(lines: string[]): string {
  const text = lines.filter(Boolean).join(" ");
  return text ? `<p class="ui-note wf-help">${escapeHtml(text)}</p>` : "";
}

function triggerRow(t: TriggerRow, i: number, last: number, others: [string, string][]): string {
  const n = (k: string): string => `triggers.${i}.${k}`;
  const fields: string[] = [selectControl(n("kind"), "Kind", t.kind, TRIGGER_KINDS.map(([k, label]) => [k, label]), true)];
  const notes = [kindHelp(TRIGGER_KINDS, t.kind)];
  if (t.kind === "event") fields.push(selectControl(n("event"), "What", t.event, EVENT_KINDS.filter(([k]) => k !== "workflow.finished").map(([k, w]) => [k, w.charAt(0).toUpperCase() + w.slice(1)])));
  if (t.kind === "daily") {
    fields.push(textControl(n("start"), "From", t.start, { width: "6rem", placeholder: "02:00" }), textControl(n("end"), "To", t.end, { width: "6rem", placeholder: "06:00" }));
    notes.push("From and To are HH:MM.");
  }
  if (t.kind === "every") {
    fields.push(
      textControl(n("every"), "Every", t.every, { width: "6rem" }),
      selectControl(n("unit"), "Unit", t.unit, [
        ["minutes", "minutes"],
        ["hours", "hours"],
      ]),
    );
    notes.push("A whole number, 1 or more.");
  }
  if (t.kind === "workflow") {
    fields.push(
      selectControl(n("workflow"), "Workflow", t.workflow, [["", "Choose one"], ...others]),
      selectControl(n("changedOnly"), "Only when", t.changedOnly ? "changed" : "any", [
        ["changed", "it changed something"],
        ["any", "it finished, whatever it did"],
      ]),
    );
    notes.push("“It changed something” skips the runs that found nothing to do.");
  }
  return `<div class="wf-row">${fields.join("")}${rowTools("triggers", i, last)}${helpLine(notes)}</div>`;
}

function conditionRow(c: ConditionRow, i: number, last: number): string {
  const n = (k: string): string => `conditions.${i}.${k}`;
  const fields: string[] = [selectControl(n("kind"), "Kind", c.kind, CONDITION_KINDS.map(([k, label]) => [k, label]), true)];
  const notes = [kindHelp(CONDITION_KINDS, c.kind)];
  if (c.kind === "window") {
    fields.push(textControl(n("start"), "From", c.start, { width: "6rem", placeholder: "02:00" }), textControl(n("end"), "To", c.end, { width: "6rem", placeholder: "06:00" }));
    notes.push("From and To are HH:MM.");
  }
  if (c.kind === "cloudCallsLeft") {
    fields.push(textControl(n("models"), "Models", c.models, { width: "16rem", placeholder: "any cloud model" }));
    notes.push("Model ids as AI › Models shows them, with commas; empty for any cloud model.");
  }
  if (c.kind === "fieldEquals" || c.kind === "fieldContains") {
    fields.push(textControl(n("field"), "Field", c.field, { width: "10rem", placeholder: "data.state" }), textControl(n("value"), c.kind === "fieldEquals" ? "Is" : "Holds", c.value, { width: "12rem" }));
    notes.push(`Field: ${PART_HELP.field}`, `Value: ${PART_HELP.value}`);
  }
  return `<div class="wf-row">${fields.join("")}${rowTools("conditions", i, last)}${helpLine(notes)}</div>`;
}

function settingControl(name: string, key: string, prop: Schema, value: string): string {
  const label = prop.title ?? key.replace(/([A-Z])/g, " $1").replace(/_/g, " ").replace(/^./, (c) => c.toUpperCase());
  const hint = [prop.description, prop.type === "array" ? "With commas" : ""].filter(Boolean).join(". ");
  if (prop.type === "boolean")
    return selectControl(name, label, value, [
      ["", prop.default === undefined ? "As the step says" : `As the step says (${prop.default ? "yes" : "no"})`],
      ["true", "Yes"],
      ["false", "No"],
    ]);
  // Left as the step says, a setting is not sent.
  if (prop.enum)
    return selectControl(name, label, value, [
      ["", prop.default === undefined ? "None" : `As the step says (${settingWords(prop, prop.default)})`],
      ...prop.enum.map((v, i): [string, string] => [String(v), prop.enumTitles?.[i] ?? String(v)]),
    ]);
  const range = prop.minimum !== undefined && prop.maximum !== undefined ? `${prop.minimum} to ${prop.maximum}` : "";
  return textControl(name, label, value, { width: prop.type === "integer" || prop.type === "number" ? "8rem" : "16rem", hint: [hint, range].filter(Boolean).join(". "), placeholder: prop.default !== undefined ? String(prop.default) : "" });
}

function stepRow(s: { step: string; settings: Record<string, string> }, i: number, last: number, known: StepInfo[]): string {
  const info = known.find((x) => x.name === s.step);
  const options: [string, string][] = known.map((x) => [x.name, x.title || x.name]);
  const props = Object.entries(info?.settingsSchema.properties ?? {});
  const settings = props.length
    ? `<div class="wf-settings">${props.map(([k, p]) => settingControl(`steps.${i}.${k}`, k, p, s.settings[k] ?? "")).join("")}</div>`
    : `<p class="ui-note">${info ? "No settings." : "The server does not have this step."}</p>`;
  return `<div class="wf-step"><div class="wf-row"><span class="wf-n">${i + 1}</span>${selectControl(`steps.${i}.step`, "Step", s.step, options, true)}${info?.description ? `<span class="ui-note wf-desc">${escapeHtml(info.description)}</span>` : ""}${rowTools("steps", i, last, true)}</div>${settings}</div>`;
}

/** A part's heading line: what it means. */
const lead = (text: string): string => `<p class="ui-note wf-lead">${escapeHtml(text)}</p>`;

function editorHtml(rows: Rows, known: StepInfo[], others: [string, string][]): string {
  const add = (list: string, label: string, disabled = false): string => button({ label, action: "wf-add", data: { list }, disabled });
  return `
    <p class="ui-note">Every kind of trigger, event, condition and step, with their settings: <a class="ui-link" href="${escapeHtml(referenceHref)}">What a workflow can use</a>.</p>
    ${section("When", `${lead(PART_HELP.when)}${rows.triggers.map((t, i) => triggerRow(t, i, rows.triggers.length - 1, others)).join("")}<div class="wf-adds">${add("triggers", "Add a trigger")}${rows.triggers.length ? "" : `<span class="ui-note">With none, it runs only by Run now.</span>`}</div>`)}
    ${section("Only if", `${lead(PART_HELP.onlyIf)}${rows.conditions.map((c, i) => conditionRow(c, i, rows.conditions.length - 1)).join("")}<div class="wf-adds">${add("conditions", "Add a condition")}${rows.conditions.length ? "" : `<span class="ui-note">None: it runs whenever a trigger says.</span>`}</div>`)}
    ${section(
      "Then",
      `${lead(PART_HELP.then)}${rows.steps.map((s, i) => stepRow(s, i, rows.steps.length - 1, known)).join("")}<div class="wf-adds">${add("steps", "Add a step", !known.length)}${known.length ? "" : `<span class="ui-note">The server has no steps yet, or does not answer.</span>`}</div><span class="ui-error" data-error="steps"></span>`,
    )}`;
}

/** The editor's rows as they are on screen. */
function sync(form: HTMLElement, rows: Rows): void {
  const value = (name: string): string | undefined => form.querySelector<HTMLInputElement | HTMLSelectElement>(`[name='${CSS.escape(name)}']`)?.value;
  rows.triggers.forEach((t, i) => {
    for (const k of ["kind", "start", "end", "every", "unit", "event", "workflow"] as const) {
      const v = value(`triggers.${i}.${k}`);
      if (v !== undefined) (t as unknown as Record<string, string>)[k] = v;
    }
    const only = value(`triggers.${i}.changedOnly`);
    if (only !== undefined) t.changedOnly = only === "changed";
  });
  rows.conditions.forEach((c, i) => {
    for (const k of ["kind", "start", "end", "models", "field", "value"] as const) {
      const v = value(`conditions.${i}.${k}`);
      if (v !== undefined) (c as unknown as Record<string, string>)[k] = v;
    }
  });
  rows.steps.forEach((s, i) => {
    const step = value(`steps.${i}.step`);
    if (step !== undefined && step !== s.step) {
      s.step = step;
      s.settings = {};
      return;
    }
    form.querySelectorAll<HTMLInputElement | HTMLSelectElement>(`[name^='steps.${i}.']`).forEach((c) => {
      const key = c.name.slice(`steps.${i}.`.length);
      if (key !== "step") s.settings[key] = c.value;
    });
  });
}

/** The editor under the form's own fields: `read` gives what the form
 *  saves, `redraw` draws it again with the steps and workflows known now. */
function mountEditor(form: HTMLElement, item: Workflow | null, known: () => StepInfo[], others: () => [string, string][]): { read: () => Rows; redraw: () => void } {
  const rows = rowsOf(item);
  const box = el(`<div class="wf-editor"></div>`);
  form.querySelector(".ui-form")?.after(box);
  const draw = (): void => {
    box.innerHTML = editorHtml(rows, known(), others());
  };
  box.addEventListener("click", (event) => {
    const b = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action^='wf-']");
    if (!b || b.disabled) return;
    sync(box, rows);
    const list = b.dataset.list as keyof Rows;
    const i = Number(b.dataset.i);
    const items = rows[list] as unknown[];
    if (b.dataset.action === "wf-add") {
      if (list === "triggers") rows.triggers.push(newTrigger());
      else if (list === "conditions") rows.conditions.push(newCondition());
      else if (known()[0]) rows.steps.push({ step: known()[0].name, settings: {} });
    } else if (b.dataset.action === "wf-remove") items.splice(i, 1);
    else if (b.dataset.action === "wf-up" && i > 0) items.splice(i - 1, 0, ...items.splice(i, 1));
    else if (b.dataset.action === "wf-down" && i < items.length - 1) items.splice(i + 1, 0, ...items.splice(i, 1));
    draw();
  });
  box.addEventListener("change", (event) => {
    if (!(event.target as HTMLElement).matches("[data-wf-redraw]")) return;
    sync(box, rows);
    draw();
  });
  draw();
  return {
    read: () => {
      sync(box, rows);
      return rows;
    },
    redraw: () => {
      sync(box, rows);
      draw();
    },
  };
}

function mountWorkflow(root: HTMLElement, id: string): () => void {
  let read: (() => Rows) | null = null;
  let formElement: HTMLElement | null = null;
  let others: [string, string][] = [];
  const fields = (w: Workflow | null): Field[] => [
    { name: "name", label: "Name", value: w?.name ?? "", required: true, hint: "As the list, History and the runs show it" },
    { name: "tries", label: "Tries when a run fails", type: "number", min: 1, value: w?.settings.maxTries ?? "", placeholder: "3", hint: "1 to 20. A failed run is tried again after 1, then 2, 4… minutes; after the last try, what it was given is passed over" },
  ];
  // The list's names and steps, when the page is opened straight from its address.
  const ready = Promise.all([allWorkflows(), steps()]).then(([rows, known]) => {
    names = Object.fromEntries(rows.map((w) => [w.id, w.name]));
    others = rows.filter((w) => w.id !== id).map((w) => [w.id, w.name]);
    stepList = known;
  });
  return mountItemPage<Workflow>(root, id, {
    view: "workflows",
    list: "Workflows",
    noun: "workflow",
    load: async (wid) => {
      await ready.catch(() => undefined);
      try {
        return await call<Workflow>("get_workflow", { id: wid });
      } catch (e) {
        if (errorText(e).endsWith("not found")) return null;
        throw e;
      }
    },
    title: (w) => w.name,
    details,
    onDetails: (element, w, reload) => {
      const unRuns = mountRuns(element, w);
      const calls = element.querySelector<HTMLElement>("[data-slot='cloud-calls']");
      const unCalls = calls ? mountCloudCalls(calls) : () => undefined;
      const toggle = (event: Event): void => {
        const box = (event.target as HTMLElement).closest<HTMLInputElement>("[data-wf='enabled']");
        if (!box) return;
        box.disabled = true;
        void turn(w, box.checked)
          .then(reload)
          .catch((e: unknown) => {
            box.checked = !box.checked;
            box.disabled = false;
            toast(`Not changed: ${errorText(e)}`, "err");
          });
      };
      element.addEventListener("change", toggle);
      return () => {
        unRuns();
        unCalls();
        element.removeEventListener("change", toggle);
      };
    },
    actions: [
      {
        label: "Run now",
        action: "run-now",
        run: async (w, reload) => {
          try {
            await request("POST", `/workflows/${encodeURIComponent(w.id)}/run`);
            toast(`“${w.name}” will run now`, "ok");
            window.setTimeout(() => void reload(), 2000);
          } catch (e) {
            toast(`Not run: ${errorText(e)}`, "err");
          }
        },
      },
    ],
    form: {
      fields,
      onForm: (form, item) => {
        formElement = form;
        const editor = mountEditor(form, item, () => stepList, () => others);
        read = editor.read;
        // A new workflow's form opens before the steps are read.
        void ready.then(() => {
          if (formElement === form && form.isConnected) editor.redraw();
        });
      },
      save: async (values, item) => {
        const rows = read?.() ?? rowsOf(item);
        const tries = typeof values.tries === "number" ? values.tries : null;
        const built = bodyOf(String(values.name ?? ""), item?.enabled ?? true, tries, rows, stepList);
        if ("errors" in built) {
          if (formElement) showErrors(formElement, built.errors);
          throw new Error(built.errors.steps ?? "Some fields need a look");
        }
        try {
          if (item) {
            await request("PUT", `/workflows/${encodeURIComponent(item.id)}`, built.body);
            return item.id;
          }
          return (await request<Workflow>("POST", "/workflows", built.body)).id;
        } catch (e) {
          const named = refusedField(errorText(e));
          if (named && formElement) showErrors(formElement, { [named.name]: named.words });
          throw e;
        }
      },
      remove: {
        label: "Delete",
        when: (w) => !w.seeded,
        consequence: () => "Its runs go with it. What it changed stays, in History.",
        run: (w) => request("DELETE", `/workflows/${encodeURIComponent(w.id)}`),
      },
    },
  });
}

// ---- One run ----

function mountRun(root: HTMLElement, runId: string): () => void {
  let closed = false;
  const view = el(`<div class="ui-page ui-item"></div>`);
  root.replaceChildren(view);
  const listHref = formatAddress({ view: "workflows", item: null });

  const draw = (d: RunDetail | null, changes: HistoryPage | null, failure = ""): void => {
    if (!d) {
      view.innerHTML = `<header class="ui-head"><h1 class="ui-path"><a href="${escapeHtml(listHref)}">Workflows</a><span aria-hidden="true">/</span><span>${failure ? "Not loaded" : "Not found"}</span></h1></header>${failure ? problem(failure) : emptyList("This run is not kept", "Its workflow may have been deleted.")}`;
      return;
    }
    const r = d.run;
    const tries = d.maxTries ?? maxTries(null);
    const s = runState(r, tries);
    const next = nextTry(r, tries);
    const { previous, next: after } = neighbours(runOrder, `run:${r.id}`);
    const step = (label: string, to: string | null): string => button({ label, action: "wf-step", disabled: to === null, data: { to: to ?? "" } });
    const facts = [
      ["State", stateLabel(s.state, s.words)],
      ...(next !== null ? [["Next try", `${escapeHtml(whenWords(next))} <span class="ui-note">· by itself</span>`]] : []),
      ["Started by", escapeHtml(startedByWords(r.trigger))],
      ["Started", escapeHtml(whenWords(r.startedAt))],
      ["Took", escapeHtml(tookWords(r) ?? "still running")],
      ...(r.eventFrom !== null ? [["Handles", `${d.events.length} ${d.events.length === 1 ? "event" : "events"} <span class="ui-note">· the same on every try</span>`]] : []),
    ]
      .map(([k, v]) => `<dt>${escapeHtml(k)}</dt><dd>${v}</dd>`)
      .join("");
    const done = r.summary?.steps ?? [];
    const failedStep = r.error ? r.error.split(":")[0] : null;
    const stepRows = [
      ...done.map((x) => `<tr><td>${escapeHtml(stepTitle(x.step, stepList))}</td><td>${stateLabel("done", "Done")}</td><td class="wf-what">${escapeHtml(summaryWords(x.summary) || (x.changed ? "Changed something" : "Changed nothing"))}</td></tr>`),
      ...(r.state === "failed" && failedStep && !done.some((x) => x.step === failedStep)
        ? [`<tr><td>${escapeHtml(stepTitle(failedStep, stepList))}</td><td>${stateLabel("failed", "Failed")}</td><td class="wf-what ui-note">See What went wrong</td></tr>`]
        : []),
    ];
    const stepsTable = stepRows.length
      ? `<table class="ui-table"><thead><tr><th scope="col">Step</th><th scope="col">State</th><th scope="col">What it did</th></tr></thead><tbody>${stepRows.join("")}</tbody></table>`
      : `<p class="ui-note">${r.state === "running" ? "Its steps are running." : "No step ended."}</p>`;
    const given = d.events.length
      ? `<table class="ui-table"><thead><tr><th scope="col">When</th><th scope="col">What happened</th><th scope="col">About</th></tr></thead><tbody>${d.events
          .map((e) => {
            const to = itemAddress(e.subjectTable, e.subjectId);
            const about =
              e.kind === "workflow.finished" && typeof e.data?.workflow === "string"
                ? `<a class="ui-link" href="${escapeHtml(workflowHref(e.data.workflow))}">${escapeHtml(names[e.data.workflow] ?? "a workflow")}</a>`
                : to && e.subjectLabel
                  ? `<a class="ui-link" href="${escapeHtml(formatAddress(to))}">${escapeHtml(e.subjectLabel)}</a>`
                  : escapeHtml(e.subjectLabel ?? "");
            const words = eventWords(e.kind);
            return `<tr><td class="ui-note">${escapeHtml(whenWords(e.at))}</td><td>${escapeHtml(words.charAt(0).toUpperCase() + words.slice(1))}</td><td>${about}</td></tr>`;
          })
          .join("")}</tbody></table>`
      : `<p class="ui-note">${r.eventFrom === null ? "Nothing: it ran by the clock or by hand." : "What it was given is no longer kept (30 days)."}</p>`;
    const made = changes?.rows.length
      ? `<table class="ui-table"><thead><tr><th scope="col">What changed</th><th scope="col">Who</th></tr></thead><tbody>${changes.rows
          .map((e) => `<tr><td><a class="ui-link" href="${escapeHtml(formatAddress({ view: "history", item: e.id }))}">${escapeHtml(changeSentence(e))}</a></td><td>${whoHtml(e)}</td></tr>`)
          .join("")}</tbody></table>${changes.total > changes.rows.length ? `<p class="ui-note">${changes.rows.length} of ${changes.total.toLocaleString()}.</p>` : ""}`
      : `<p class="ui-note">${changes ? "None." : ""}</p>`;
    view.innerHTML = `
      <header class="ui-head">
        <h1 class="ui-path"><a href="${escapeHtml(listHref)}">Workflows</a><span aria-hidden="true">/</span><a href="${escapeHtml(workflowHref(r.workflowId))}">${escapeHtml(d.workflowName || "Deleted workflow")}</a><span aria-hidden="true">/</span><span>Run of ${escapeHtml(whenWords(r.startedAt))}</span></h1>
        <div class="ui-actions">
          ${button({ label: "Back to the workflow", action: "wf-back" })}
          ${previous || after ? step("Previous", previous) + step("Next", after) : ""}
          ${next !== null ? button({ label: "Try again now", kind: "main", action: "wf-again" }) : ""}
        </div>
      </header>
      <div class="ui-details wf-run">
        <div class="wf-about">${section("About this run", `<dl class="ui-facts">${facts}</dl>`)}<p class="ui-note">A failed run is tried again with what it was given, after 1, 2, 4… minutes, up to its workflow's tries. Then what it was given is passed over.</p></div>
        <div class="wf-rest">
          ${r.error ? section("What went wrong", `<div class="ui-problem">${escapeHtml(r.error)}</div>`) : ""}
          ${section("Steps", stepsTable)}
          ${section("What it was given", given)}
          ${section("Changes it made", made)}
        </div>
      </div>`;
  };

  let detail: RunDetail | null = null;
  const load = async (): Promise<void> => {
    try {
      const [d] = await Promise.all([
        call<RunDetail>("get_workflow_run", { id: runId }).catch((e: unknown) => {
          if (errorText(e).endsWith("not found")) return null;
          throw e;
        }),
        steps().then((k) => (stepList = k)),
        allWorkflows()
          .then((rows) => (names = Object.fromEntries(rows.map((w) => [w.id, w.name]))))
          .catch(() => undefined),
      ]);
      detail = d;
      if (closed) return;
      draw(detail, null);
      if (!detail) return;
      const changes = await call<HistoryPage>("list_history", { filter: { run: runId, class: "change", page: 1, perPage: 20 } }).catch(() => null);
      if (!closed) draw(detail, changes);
    } catch (e) {
      if (!closed) draw(null, null, `Could not load this run: ${errorText(e)}`);
    }
  };

  view.addEventListener("click", (event) => {
    const b = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action]");
    if (!b || b.disabled || !detail) return;
    if (b.dataset.action === "wf-back") goTo("workflows", detail.run.workflowId);
    else if (b.dataset.action === "wf-step" && b.dataset.to) goTo("workflows", b.dataset.to);
    else if (b.dataset.action === "wf-again") {
      b.disabled = true;
      void request("POST", `/workflows/${encodeURIComponent(detail.run.workflowId)}/run`)
        .then(() => {
          toast("It will be tried again now", "ok");
          window.setTimeout(() => void load(), 2000);
        })
        .catch((e: unknown) => {
          b.disabled = false;
          toast(`Not run: ${errorText(e)}`, "err");
        });
    }
  });

  void load();
  return () => {
    closed = true;
  };
}

// ---- What a workflow can use ----

function referenceHtml(known: StepInfo[] | null, all: Workflow[], failure: string): string {
  const table = (head: string[], rows: string[][]): string =>
    `<table class="ui-table"><thead><tr>${head.map((h) => `<th scope="col">${escapeHtml(h)}</th>`).join("")}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join("")}</tr>`).join("")}</tbody></table>`;
  const kinds = (list: [string, string, string][]): string => table(["Kind", "What it does"], list.map(([, label, help]) => [escapeHtml(label), `<span class="ui-note">${escapeHtml(help)}</span>`]));
  const events = table(
    ["What happens", "Its kind"],
    EVENT_KINDS.filter(([k]) => k !== "workflow.finished").map(([k, w]) => [escapeHtml(w.charAt(0).toUpperCase() + w.slice(1)), `<code class="ui-note">${escapeHtml(k)}</code>`]),
  );
  const stepRows = (known ?? []).map((s) => {
    const settings = settingLines(s.settingsSchema);
    const users = usedBy(all, s.name);
    return [
      `${escapeHtml(s.title || s.name)}<br /><code class="ui-note">${escapeHtml(s.name)}</code>`,
      `<span class="ui-note">${escapeHtml(s.description)}</span>`,
      settings.length ? `<ul class="wf-ref-list">${settings.map((x) => `<li>${escapeHtml(x.label)}${x.about ? ` <span class="ui-note">· ${escapeHtml(x.about)}</span>` : ""}</li>`).join("")}</ul>` : `<span class="ui-note">None</span>`,
      users.length ? users.map((w) => `<a class="ui-link" href="${escapeHtml(workflowHref(w.id))}">${escapeHtml(w.name)}</a>`).join(", ") : `<span class="ui-note">None</span>`,
    ];
  });
  const steps = known === null ? "" : stepRows.length ? table(["Step", "What it does", "Settings", "Used by"], stepRows) : `<p class="ui-note">The server has no steps, or does not answer.</p>`;
  return `
    <header class="ui-head">
      <h1 class="ui-path"><a href="${escapeHtml(formatAddress({ view: "workflows", item: null }))}">Workflows</a><span aria-hidden="true">/</span><span>What a workflow can use</span></h1>
    </header>
    <div class="wf-ref">
      ${section("When: triggers", `${lead(PART_HELP.when)}${kinds(TRIGGER_KINDS)}`)}
      ${section("Something happens: the events", `${lead("What a “Something happens” trigger can wait for. A workflow finishing is its own trigger, After another workflow.")}${events}`)}
      ${section("Only if: conditions", `${lead(PART_HELP.onlyIf)}${kinds(CONDITION_KINDS)}<p class="ui-note">${escapeHtml(`The field: ${PART_HELP.field} The value: ${PART_HELP.value}`)}</p>`)}
      ${section("Then: steps", `${lead(PART_HELP.then)}${problem(failure)}${steps}`)}
    </div>`;
}

function mountReference(root: HTMLElement): () => void {
  let closed = false;
  const view = el(`<div class="ui-page ui-item"></div>`);
  root.replaceChildren(view);
  view.innerHTML = referenceHtml(null, [], "");
  void (async () => {
    let failure = "";
    let known: StepInfo[] = [];
    let all: Workflow[] = [];
    try {
      [known, all] = await Promise.all([
        request<{ steps: StepInfo[] }>("GET", "/workflow-steps").then((r) => r.steps),
        allWorkflows(),
      ]);
      knownSteps = known;
    } catch (e) {
      failure = `Could not load the steps: ${errorText(e)}`;
    }
    if (!closed) view.innerHTML = referenceHtml([...known].sort((a, b) => (a.title || a.name).localeCompare(b.title || b.name)), all, failure);
  })();
  return () => {
    closed = true;
  };
}

export function mount(
root: HTMLElement, item: string | null): () => void {
  if (item === null) return mountList(root);
  if (item.startsWith("run:")) return mountRun(root, item.slice(4));
  if (item === REFERENCE) return mountReference(root);
  return mountWorkflow(root, item);
}
