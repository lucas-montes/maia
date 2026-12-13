import { api, type ModelStatus } from "../../lib/api";
import {
  aiApi,
  choices,
  documentOf,
  failedShare,
  FIELD_GROUPS,
  figureWords,
  KINDS,
  kindWords,
  LOGICS,
  logicLabel,
  moved,
  routeModels,
  routeWords,
  seconds,
  taskLabel,
  TASKS,
  type AiModel,
  type AiModels,
  type ErrorFilter,
  type ErrorPage,
  type LocalModels,
  type ModelInput,
  type Logic,
  type ReadKind,
  type ReceiptReading,
  type Route,
  type Strategies,
  type TaskName,
} from "../../lib/aiSetup";
import { formatAddress } from "../../lib/address";
import { escapeHtml } from "../../lib/dom";
import { when } from "../../lib/syncText";
import { confirmDialog, toast } from "../../lib/overlay";
import { fieldsHtml, rawValues, readValues, showErrors, type Field } from "../../ui/form";
import { PAGE_SIZE, PAGE_SIZES } from "../../ui/listState";
import { pagerHtml, wirePager } from "../../ui/pager";
import { button, emptyList, errorText, problem, stateLabel, type State } from "../../ui/parts";
import { providerLabel } from "./providers";
import { strip } from "./rows";

/* Settings › Models & pipelines: four tabs over the server's `/ai/*` routes.
   Reading: the strategies that read receipts and statements (named steps and
   how to run them, offered by Read ▾; one per kind reads new documents) and
   the routes that match receipts. Field trust: which model's answer
   wins per group of fields. Models: add, change, test, turn off, delete.
   Errors: the log, filtered and paged, and how long it is kept. Every change
   is sent at once and the server applies it without a restart. */

type Tab = "reading" | "trust" | "models" | "errors";

const TABS: [Tab, string][] = [
  ["reading", "Reading"],
  ["trust", "Field trust"],
  ["models", "Models"],
  ["errors", "Errors"],
];

/** What the Reading tab shows: a kind's strategies, or the matching routes. */
type Section = ReadKind | "matching";

const SECTIONS: [Section, string][] = [
  ["receipt", "Receipts"],
  ["statement", "Statements"],
  ["matching", "Match receipts"],
];

/** The task field trust is set on: every receipt strategy's readings are merged by it. */
const TRUST_TASK: TaskName = "receiptOcr";

/** Field names the checks and the cleaning write, for the Errors filter. */
const FIELDS = ["date", "website", "vat_number", "tax_id", "vat", "lines_total", "line_prices"];

const HEALTH_MS = 10_000;

// Kept between visits, so the page opens where it was left.
let tab: Tab = "reading";
let section: Section = "receipt";
let filter: ErrorFilter = { page: 0, perPage: PAGE_SIZE };

/** A model's state right now, in words. */
export function healthWords(h: ModelStatus): { words: string; state: State; hint: string } {
  const calls = `${h.inFlight} of ${h.maxConcurrent} call${h.maxConcurrent === 1 ? "" : "s"} at once${h.requestsPerMinute ? `, at most ${h.requestsPerMinute} a minute` : ""}`;
  const why = [h.failure?.replace(/_/g, " "), h.lastError].filter(Boolean).join(": ");
  if (h.state === "disabled") return { words: "Key refused: asked only when no other model answers", state: "failed", hint: [why, "A new key in the secrets file brings it back after a restart."].filter(Boolean).join(". ") };
  if (!h.available && h.coolingUntil) return { words: `Resting until ${clock(h.coolingUntil)}: asked only when no other model answers`, state: "waiting", hint: why };
  return { words: h.inFlight ? `Reading, ${calls}` : "Ready", state: "done", hint: h.inFlight ? "" : calls };
}

const clock = (ms: number): string => new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

/** Served by Gemini, OpenRouter or OpenAI itself: those need a key. */
export function needsKey(m: Pick<AiModel, "provider" | "baseUrl" | "model">): boolean {
  return !["Ollama (local)", "OpenAI-compatible"].includes(serviceOf(m));
}

/** Who serves a model, in words; no address is the provider's own. */
function serviceOf(m: Pick<AiModel, "provider" | "baseUrl" | "model">): string {
  if (!m.baseUrl?.trim()) return { gemini: "Gemini", openrouter: "OpenRouter" }[m.provider] ?? "OpenAI";
  return providerLabel({ provider: m.provider as "openai", baseUrl: m.baseUrl, model: m.model });
}

/** Used by a strategy or a route, and cannot be called: turned off, or without the key it needs. */
export function brokenModels(models: AiModel[]): AiModel[] {
  return models.filter((m) => m.tasks.length > 0 && (!m.enabled || (!m.keySet && needsKey(m))));
}

/** The line about models in the list of sections. */
export function modelsStatus(ai: AiModels | null | undefined, health: ModelStatus[] | null | undefined): { words: string; state?: "waiting" | "failed" } {
  if (!ai) return { words: "" };
  const broken = brokenModels(ai.models);
  if (broken.length) return { words: broken.length === 1 ? `${broken[0].id} cannot be used` : `${broken.length} cannot be used`, state: "waiting" };
  const resting = (health ?? []).filter((h) => !h.available);
  if (resting.length) return { words: resting.length === 1 ? `${resting[0].modelId} is resting` : `${resting.length} resting`, state: "waiting" };
  const n = ai.models.length;
  return { words: n === 0 ? "None" : n === 1 ? "1 model" : `${n} models` };
}

/** Why a model cannot be called, or null. */
function unusable(m: AiModel): string | null {
  if (!m.enabled) return "Turned off";
  if (!m.keySet && needsKey(m)) return "No key";
  return null;
}

const options = (list: AiModel[], chosen: string | null, none?: string): string =>
  (none !== undefined ? `<option value="">${escapeHtml(none)}</option>` : "") +
  list.map((m) => `<option value="${escapeHtml(m.id)}"${m.id === chosen ? " selected" : ""}>${escapeHtml(m.id === m.model ? m.id : `${m.id} (${m.model})`)}</option>`).join("");

export interface Hooks {
  /** Something went wrong, said above the section; "" clears it. */
  say: (message: string) => void;
  /** The models or their health changed, for the line in the list. */
  changed: (ai: AiModels | null, health: ModelStatus[] | null) => void;
}

export function mountModels(body: HTMLElement, hooks: Hooks): { draw: () => void; close: () => void } {
  let closed = false;
  let ai: AiModels | null = null;
  let health: ModelStatus[] | null = null;
  let pipelines: Partial<Record<TaskName, Route[]>> | null = null;
  let strategies: Strategies | null = null;
  /** The strategy being added (no id) or changed, as on screen. */
  let form: { id: string | null; name: string; logic: Logic; steps: Route[] } | null = null;
  let formProblem = "";
  /** When a receipt reading is incomplete. */
  let reading: ReceiptReading | null = null;
  /** How long an idle local model stays loaded. */
  let local: LocalModels | null = null;
  /** Field trust as on screen; `saved` as the server has it. */
  let trust: Record<string, string[]> | null = null;
  let savedTrust = "";
  let errors: ErrorPage | null = null;
  /** The route or step being edited: its index, or -1 for a new one. */
  let editing: number | null = null;
  /** The model being edited: its id, or "" for a new one. */
  let modelForm: string | null = null;
  let modelProblem = "";
  const tested: Record<string, [State, string]> = {};
  /** What is on screen, so an unchanged page is not drawn again. */
  let drawn = "";

  const fail = (e: unknown): void => {
    if (!closed) hooks.say(errorText(e));
  };

  // ---- Loading ----

  const loadModels = async (): Promise<void> => {
    const [m, p, s, r, l] = await Promise.all([aiApi.models(), aiApi.pipelines(), aiApi.strategies(), aiApi.reading(), aiApi.local()]);
    ai = m;
    pipelines = p.pipelines;
    strategies = s;
    reading = r;
    local = l;
    hooks.changed(ai, health);
  };
  const loadHealth = async (): Promise<void> => {
    try {
      const res = await api.modelHealth();
      health = res.success && res.data ? res.data.models : null;
    } catch {
      health = null;
    }
    hooks.changed(ai, health);
  };
  const loadTrust = async (): Promise<void> => {
    const t = await aiApi.trust(TRUST_TASK);
    trust = t.groups;
    savedTrust = JSON.stringify(trust);
  };
  const loadErrors = async (): Promise<void> => {
    errors = await aiApi.errors(filter);
  };
  /** What the open tab needs, then drawn. */
  const load = async (): Promise<void> => {
    try {
      await Promise.all([loadModels(), loadHealth(), tab === "trust" && !trust ? loadTrust() : null, tab === "errors" ? loadErrors() : null]);
      hooks.say("");
    } catch (e) {
      fail(`Could not read the models: ${errorText(e)}`);
    }
    draw();
  };

  // ---- Drawing ----

  const healthOf = (id: string): ModelStatus | undefined => health?.find((h) => h.modelId === id);
  const modelOf = (id: string): AiModel | undefined => ai?.models.find((m) => m.id === id);

  /** The worst state of a route's models right now. */
  const routeNow = (r: Route): string => {
    for (const id of routeModels(r)) {
      const m = modelOf(id);
      if (!m) return stateLabel("failed", `${id} does not exist`);
      const why = unusable(m);
      if (why) return stateLabel("failed", `${id}: ${why}`);
      const h = healthOf(id);
      if (h && !h.available) return stateLabel(healthWords(h).state, `${id}: ${shortHealth(h)}`);
    }
    return health ? stateLabel("done", "Ready") : "";
  };

  const tabs = (): string =>
    `<div class="ui-switch set-tabs" role="group" aria-label="Part">${TABS.map(([key, words]) => `<button type="button" data-action="tab" data-value="${key}" aria-pressed="${tab === key}">${words}</button>`).join("")}</div>`;

  /** A route as its editor shows it; `two` with no first step chosen yet. */
  interface Draft {
    two: boolean;
    ocr: string;
    model: string;
    picture: boolean;
  }
  const draftOf = (r: Route | null): Draft => ({ two: Boolean(r?.ocrModelId), ocr: r?.ocrModelId ?? "", model: r?.modelId ?? "", picture: r?.withPicture !== false });

  const routeEditor = (d: Draft, vision: boolean): string => {
    const models = ai?.models ?? [];
    const kind = vision
      ? `<label>Route<select class="ui-field" data-route="kind"><option value="one"${d.two ? "" : " selected"}>One model reads the picture</option><option value="two"${d.two ? " selected" : ""}>Two steps: transcribe, then fill</option></select></label>`
      : "";
    const first = d.two ? `<label>Transcribes<select class="ui-field" data-route="ocr">${options(choices(models, true, d.ocr), d.ocr, "Choose a model")}</select></label>` : "";
    const pictures = d.two ? d.picture : vision;
    const second = `<label>${d.two ? "Fills the schema" : vision ? "Reads the picture" : "Model"}<select class="ui-field" data-route="model">${options(choices(models, pictures, d.model), d.model, "Choose a model")}</select></label>`;
    const picture = d.two ? `<label class="set-check"><input type="checkbox" data-route="picture"${d.picture ? " checked" : ""} /> Also send the picture</label>` : "";
    return `<tr class="ui-editing"><td colspan="5"><div class="set-route-edit">${kind}${first}${second}${picture}<span class="ui-actions">${button({ label: "Cancel", action: "route-cancel" })}${button({ label: "Save", kind: "main", action: "route-save" })}</span></div></td></tr>`;
  };

  /** Steps or routes in order, each with its state now, moved, edited and
   *  removed in place; `editing` opens the route editor on one, or -1 for a new one. */
  const routesTable = (routes: Route[], vision: boolean, empty: [string, string]): string => {
    const rows = routes.map((r, i) => {
      if (editing === i) return routeEditor(draftOf(r), vision);
      const what = r.ocrModelId ? `Transcribes, then fills the schema${r.withPicture ? " with the picture" : " from the text alone"}` : vision ? "Reads the picture" : "Reads the text";
      // Figures are kept per model: a two-step route shows its second model's, named.
      const fig = figureWords(modelOf(r.modelId)?.figures);
      const figWords = r.ocrModelId ? `${r.modelId}: ${fig.words}` : fig.words;
      return `<tr><td class="ui-number">${i + 1}</td><td>${escapeHtml(routeWords(r))}<small>${what}</small></td><td>${routeNow(r)}</td><td>${stateLabel(fig.state, figWords)}</td>
        <td class="ui-row-actions"><div>${button({ label: "↑", action: "route-up", data: { index: String(i) }, disabled: i === 0, hint: "Earlier" })}${button({ label: "↓", action: "route-down", data: { index: String(i) }, disabled: i === routes.length - 1, hint: "Later" })}${button({ label: "Edit", action: "route-edit", data: { index: String(i) } })}${button({ label: "Remove", kind: "danger", action: "route-remove", data: { index: String(i) } })}</div></td></tr>`;
    });
    if (editing === -1) rows.push(routeEditor(draftOf(null), vision));
    return rows.length
      ? `<table class="ui-table set-table"><thead><tr><th class="ui-number">#</th><th>Model</th><th>Now</th><th>Over the last ${ai?.retentionDays ?? 30} days</th><th class="ui-row-actions"><span class="sr-only">Actions</span></th></tr></thead><tbody>${rows.join("")}</tbody></table>`
      : emptyList(...empty);
  };

  const sections = (): string =>
    `<div class="ui-switch" role="group" aria-label="What">${SECTIONS.map(([key, words]) => `<button type="button" data-action="section" data-value="${key}" aria-pressed="${key === section}">${words}</button>`).join("")}</div>`;

  /** The strategy form's own fields; `how` says what the chosen logic does. */
  const strategyFields = (how: string): Field[] => [
    { name: "name", label: "Name", required: true, value: form?.name ?? "", placeholder: "Small models", check: (t) => (t.length <= 60 ? null : "At most 60 characters") },
    { name: "logic", label: "How", type: "select", required: true, value: form?.logic ?? "first", options: LOGICS.map(([l, words]): [string, string] => [l, words]), hint: how },
  ];

  /** The strategy being added or changed. */
  const strategyFormHtml = (kind: ReadKind): string => {
    if (!form) return "";
    const logic = LOGICS.find(([l]) => l === form!.logic)!;
    const what = kind === "receipt" ? "receipt" : "statement";
    return `<form class="set-block set-form" data-strategy-form><div class="set-block-head"><h3>${form.id ? `Change ${escapeHtml(form.name)}` : `Add a ${what} strategy`}</h3><span class="ui-actions">${button({ label: "Cancel", action: "strategy-cancel" })}${button({ label: "Save", kind: "main", submit: true })}</span></div>${problem(formProblem)}
      <div class="set-form-fields">${fieldsHtml(strategyFields(logic[2]))}</div>
      <div class="set-block-head"><div><h3>Steps</h3><p>${kind === "receipt" ? "Only models that read pictures, alone or after one that transcribes." : "Each model reads the PDF's text."} A local model is unloaded once the steps that use it are done.</p></div>${button({ label: "Add step", action: "route-add", disabled: editing !== null })}</div>
      ${routesTable(form.steps, kind === "receipt", ["No steps", "Add one: a strategy needs at least one."])}
      ${form.id ? `<div class="set-form-end">${button({ label: "Delete strategy", kind: "danger", action: "strategy-delete" })}<span class="ui-note">Readings it made stay.</span></div>` : ""}</form>`;
  };

  /** A kind's strategies, the one that reads new documents, and for receipts what incomplete means. */
  const strategiesHtml = (kind: ReadKind): string => {
    const mine = strategies?.strategies.filter((s) => s.kind === kind) ?? [];
    const automatic = strategies?.automatic[kind] ?? null;
    const noun = kind === "receipt" ? "receipts" : "statements";
    const rows = mine.map((s) => {
      const now = s.steps.map(routeNow).find((h) => h && !h.includes("Ready")) ?? (health ? stateLabel("done", "Ready") : "");
      return `<tr><td>${escapeHtml(s.name)}${s.id === automatic ? `<small>Reads new ${noun}</small>` : ""}</td><td>${escapeHtml(logicLabel(s.logic))}</td><td>${s.steps.map((r) => escapeHtml(routeWords(r))).join(", ")}</td><td>${s.available ? now : stateLabel("failed", "Cannot run")}</td>
        <td class="ui-row-actions"><div>${button({ label: "Edit", action: "strategy-edit", data: { value: s.id }, disabled: form !== null })}</div></td></tr>`;
    });
    const table = rows.length
      ? `<table class="ui-table set-table"><thead><tr><th>Strategy</th><th>How</th><th>Steps</th><th>Now</th><th class="ui-row-actions"><span class="sr-only">Actions</span></th></tr></thead><tbody>${rows.join("")}</tbody></table>`
      : emptyList("No strategies", `Add one: until then ${noun} are not read.`);
    const pick = `<select class="ui-field" data-automatic="${kind}" aria-label="The strategy that reads new ${noun}"><option value="">None: read only from Read ▾</option>${mine.map((s) => `<option value="${escapeHtml(s.id)}"${s.id === automatic ? " selected" : ""}>${escapeHtml(s.name)}</option>`).join("")}</select>`;
    const usual = strip("New " + noun, "Saved at once.", `<div class="set-row"><span>Read by</span><span>${pick}<small>${kind === "receipt" ? "Each picture the phone or this computer sends, and Read on a receipt not read yet." : "Each Firstrade PDF imported."} A read cut short by a restart carries on from its step.</small></span><span></span></div>`);
    const receipts =
      kind === "receipt"
        ? strip(
            "When a reading is incomplete",
            "Saved at once.",
            `<div class="set-row"><span>Too much is</span><span><form class="set-retention" data-reading-form><label><input class="ui-field ui-field-number" type="text" inputmode="numeric" name="minMissing" value="${reading?.minMissing ?? 3}" aria-label="Missing fields or failed checks that are too many" /> or more missing fields or failed checks</label>${button({ label: "Save", submit: true })}</form><small>Or a missing total, date, currency or shop. An Until complete strategy reads on past such a reading.</small></span><span></span></div>`,
          ) +
          strip(
            "When several readings exist",
            "",
            `<div class="set-row"><span>Field trust</span><span>Each time a receipt is read, the current reading takes each group of fields from the model you trust most for it, among every model's latest reading, if its value passes the checks. The same for every strategy.</span><span class="ui-actions">${button({ label: "Set field trust", action: "tab", data: { value: "trust" } })}</span></div>`,
          )
        : "";
    return `${strategyFormHtml(kind)}<div class="set-block"><div class="set-block-head"><div><h3>Strategies</h3><p>Named steps and how to run them. Read ▾ on ${noun} offers each.</p></div>${button({ label: "Add strategy", kind: "main", action: "strategy-add", disabled: form !== null })}</div>${table}</div>${usual}${receipts}`;
  };

  const matchingHtml = (): string =>
    `<div class="set-block"><div class="set-block-head"><div><h3>Routes, tried in order</h3><p>The first that gives a usable answer wins; a model that is resting is tried last.</p></div>${button({ label: "Add route", kind: "main", action: "route-add", disabled: editing !== null })}</div>${routesTable(pipelines?.receiptMatching ?? [], false, ["No routes", "Add one: until then receipts are matched by the rules alone."])}</div>`;

  const readingHtml = (): string => `${sections()}${section === "matching" ? matchingHtml() : strategiesHtml(section)}`;

  const trustHtml = (): string => {
    if (!trust || !ai) return "";
    const pickable = ai.models.filter((m) => m.vision);
    const rows = FIELD_GROUPS.map((g) => {
      const list = trust![g.id] ?? [];
      const chips = list
        .map(
          (id, i) =>
            `<li><span>${i + 1} · ${escapeHtml(id)}</span>${button({ label: "↑", action: "trust-up", data: { group: g.id, index: String(i) }, disabled: i === 0, hint: "Trust it more" })}${button({ label: "✕", action: "trust-remove", data: { group: g.id, index: String(i) }, hint: `Take ${id} out` })}</li>`,
        )
        .join("");
      const left = pickable.filter((m) => !list.includes(m.id));
      const add = left.length ? `<select class="ui-field" data-trust-add="${g.id}" aria-label="Add a model to ${escapeHtml(g.label)}">${options(left, null, "Add a model")}</select>` : "";
      return `<tr><td>${escapeHtml(g.label)}<small>${escapeHtml(g.fields)}</small></td><td><div class="set-trust">${list.length ? `<ol>${chips}</ol>` : `<span class="ui-note">Most complete reading</span>`}${add}</div></td></tr>`;
    });
    const changed = JSON.stringify(trust) !== savedTrust;
    return `<div class="set-block"><div class="set-block-head"><div><h3>Receipts</h3><p>Each group comes from the first model in its order that has a reading of the receipt and whose value passes the group's checks. A group with no model, or none that passes, takes the most complete reading's. Your own corrections are never replaced.</p></div><span class="ui-actions">${button({ label: "Clear all", action: "trust-clear", disabled: !Object.values(trust).some((l) => l.length), hint: "Every group from the most complete reading" })}${button({ label: changed ? "Save" : "Saved", kind: "main", action: "trust-save", disabled: !changed })}</span></div>
      <table class="ui-table set-table"><thead><tr><th>Group</th><th>Trusted, in order</th></tr></thead><tbody>${rows.join("")}</tbody></table></div>`;
  };

  const modelFields = (m: AiModel | null): Field[] => [
    ...(m ? [] : [{ name: "id", label: "Name", required: true, hint: "Letters, digits and . _ : -. The key goes under models.<name> in the secrets file", check: (t: string) => (/^[A-Za-z0-9][A-Za-z0-9._:-]{0,63}$/.test(t) && t !== "merged" ? null : "Letters, digits and . _ : -, at most 64") }]),
    { name: "provider", label: "Spoken to as", type: "select", required: true, value: m?.provider ?? "openai", options: [["openai", "OpenAI-compatible (OpenAI, Ollama, llama.cpp…)"], ["gemini", "Gemini"], ["openrouter", "OpenRouter"]] },
    { name: "model", label: "Model", required: true, value: m?.model ?? "", placeholder: "gemma4:e2b" },
    { name: "baseUrl", label: "Address", value: m?.baseUrl ?? "", placeholder: "http://localhost:11434/v1", hint: "Empty: the provider's own" },
    { name: "vision", label: "Reads pictures", type: "select", value: m ? String(m.vision) : "true", options: [["true", "Yes"], ["false", "No: text only"]] },
    { name: "maxConcurrent", label: "Calls at once", type: "number", min: 1, value: m?.maxConcurrent ?? null, hint: "Empty: 1 on this computer, 4 elsewhere" },
    { name: "requestsPerMinute", label: "Calls a minute", type: "number", min: 1, value: m?.requestsPerMinute ?? null, hint: "Empty: no limit" },
    ...(m ? [{ name: "enabled", label: "Used", type: "select" as const, value: String(m.enabled), options: [["true", "Yes"], ["false", "No: its routes are skipped"]] as [string, string][] }] : []),
  ];

  const modelFormHtml = (): string => {
    if (modelForm === null) return "";
    const m = modelForm ? (modelOf(modelForm) ?? null) : null;
    return `<form class="set-block set-form" data-model-form><div class="set-block-head"><h3>${m ? `Change ${escapeHtml(m.id)}` : "Add a model"}</h3><span class="ui-actions">${button({ label: "Cancel", action: "model-cancel" })}${button({ label: "Save", kind: "main", submit: true })}</span></div>${problem(modelProblem)}<div class="set-form-fields">${fieldsHtml(modelFields(m))}</div>${m ? `<div class="set-form-end">${button({ label: "Delete model", kind: "danger", action: "model-delete", data: { model: m.id } })}<span class="ui-note">${escapeHtml(deleteWords(m))}</span></div>` : ""}</form>`;
  };

  const modelsHtml = (): string => {
    if (!ai) return "";
    const since = new Date(Date.now() - ai.retentionDays * 86_400_000).toLocaleDateString();
    const rows = ai.models.map((m) => {
      const h = healthOf(m.id);
      const why = unusable(m);
      const now = why ? `${stateLabel(m.enabled ? "waiting" : "busy", why)}${why === "No key" ? `<small>Add models.${escapeHtml(m.id)} to the secrets file</small>` : ""}` : h ? stateLabel(healthWords(h).state, shortHealth(h)) : "";
      const key = !needsKey(m) ? "No key needed" : m.keySet ? "Key set" : "No key";
      const result = tested[m.id];
      const actions = [
        button({ label: "Test", action: "model-test", data: { model: m.id }, hint: "Send one tiny question and time the answer" }),
        h && !h.available ? button({ label: "Try now", action: "try-now", data: { model: m.id }, hint: "Forget its rest" }) : "",
        button({ label: "Edit", action: "model-edit", data: { model: m.id } }),
      ].join("");
      return `<tr><td>${escapeHtml(m.id)}<small>${escapeHtml(m.model)}</small></td>
        <td>${escapeHtml(serviceOf(m))}<small>${escapeHtml(key)} · ${m.origin === "nix" ? "from Nix" : "added here"}</small></td>
        <td>${m.vision ? "Pictures" : "Text only"}</td>
        <td>${now}${result ? `<small class="ui-state-${result[0]}" aria-live="polite">${escapeHtml(result[1])}</small>` : ""}</td>
        <td class="ui-number">${m.figures.ok.toLocaleString()} / ${m.figures.calls.toLocaleString()}</td>
        <td class="ui-number">${failedShare(m.figures)}</td>
        <td class="ui-number">${seconds(m.figures.averageMs)}</td>
        <td class="ui-row-actions"><div>${actions}</div></td></tr>`;
    });
    return `${modelFormHtml()}<div class="set-block"><div class="set-block-head"><div><h3>Every model the server can call</h3><p>Figures since ${escapeHtml(since)} (errors are kept ${ai.retentionDays} days). Models from Nix are added once; what you change here stays. Keys are set in ${escapeHtml(ai.secretsFile)}, never here, and read at the next restart.</p></div>${button({ label: "Add model", kind: "main", action: "model-add", disabled: modelForm !== null })}</div>
      ${rows.length ? `<div class="set-scroll"><table class="ui-table set-table"><thead><tr><th>Model</th><th>Where</th><th>Reads</th><th>Now</th><th class="ui-number">Usable / calls</th><th class="ui-number">Checks failed</th><th class="ui-number">Time</th><th class="ui-row-actions"><span class="sr-only">Actions</span></th></tr></thead><tbody>${rows.join("")}</tbody></table></div>` : emptyList("No models", "Add one, or declare them in Nix under services.maia.models.")}</div>${localHtml()}`;
  };

  /** How long an idle local model stays loaded. */
  const localHtml = (): string =>
    local
      ? `<div class="set-block"><div class="set-block-head"><div><h3>Local models</h3><p>Once no call waits for a model on this machine or the local network, it is unloaded from the server's memory after this pause, so a batch keeps it loaded. Ollama only; 0 keeps it loaded.</p></div>
        <form class="set-retention" data-local-form><label>Seconds<input class="ui-field ui-field-number" type="text" inputmode="numeric" name="unloadAfterSecs" value="${local.unloadAfterSecs}" aria-label="Seconds an idle local model stays loaded" /></label>${button({ label: "Save", submit: true })}</form></div></div>`
      : "";

  const errorsHtml = (): string => {
    if (!errors || !ai) return "";
    const e = errors;
    const select = (name: keyof ErrorFilter, label: string, opts: [string, string][]): string =>
      `<label>${label}<select class="ui-field" data-filter="${name}">${opts.map(([v, w]) => `<option value="${escapeHtml(v)}"${String(filter[name] ?? "") === v ? " selected" : ""}>${escapeHtml(w)}</option>`).join("")}</select></label>`;
    const fields = [...new Set([...FIELDS, ...e.rows.map((r) => r.field ?? "").filter(Boolean)])];
    const filters = `<div class="ui-filters">${select("model", "Model", [["", "All"], ...ai.models.map((m): [string, string] => [m.id, m.id])])}${select("task", "Task", [["", "All"], ...TASKS.map((t): [string, string] => [t.id, t.label])])}${select("kind", "Kind", KINDS)}${select("field", "Field", [["", "All"], ...fields.map((f): [string, string] => [f, f])])}<span class="ui-count">${countWords(e)}</span></div>`;
    const rows = e.rows.map((r) => {
      const k = kindWords(r.kind);
      const doc = documentOf(r.source);
      const docHtml = !doc ? "–" : "receipt" in doc ? `<a href="${formatAddress({ view: "receipts", item: doc.receipt })}">Receipt</a>` : escapeHtml(doc.text);
      return `<tr><td class="set-when">${escapeHtml(when(r.createdAt))}</td><td>${escapeHtml(r.modelId)}</td><td>${escapeHtml(taskLabel(r.task))}</td><td>${docHtml}</td><td>${stateLabel(k.state, k.words)}</td><td>${escapeHtml(r.field ?? "–")}</td><td class="set-seen">${escapeHtml(r.seen ?? "")}</td><td>${escapeHtml(r.detail)}</td></tr>`;
    });
    const pages = Math.max(1, Math.ceil(e.total / filter.perPage));
    return `<div class="set-block"><div class="set-block-head"><div><h3>Kept for</h3><p>Failed calls, values the cleaning fixed and failed checks. Older ones are deleted each day, with the failed attempts in the reading history; usable readings are kept. The figures on Models count this window.</p></div>
        <form class="set-retention" data-retention><label>Days<input class="ui-field ui-field-number" type="text" inputmode="numeric" name="days" value="${e.retentionDays}" aria-label="Days errors are kept" /></label>${button({ label: "Save", submit: true })}</form></div>
        <p class="set-counts">${stateLabel("failed", `${e.failedCalls.toLocaleString()} failed calls`)} ${stateLabel("busy", `${e.cleaned.toLocaleString()} values fixed`)} ${stateLabel("waiting", `${e.failedChecks.toLocaleString()} failed checks`)}</p></div>
      <div class="set-block">${filters}
      ${rows.length ? `<div class="set-scroll"><table class="ui-table set-table"><thead><tr><th>When</th><th>Model</th><th>Task</th><th>Document</th><th>Kind</th><th>Field</th><th>The model gave</th><th>What was done</th></tr></thead><tbody>${rows.join("")}</tbody></table></div>${pagerHtml(filter.page, pages, e.total, filter.perPage, PAGE_SIZES)}` : emptyList("Nothing went wrong", filter.model || filter.task || filter.kind || filter.field ? "Nothing matches these filters." : "Errors show here as the models make them.")}</div>`;
  };

  const draw = (): void => {
    if (closed) return;
    const focusKey = (() => {
      const a = document.activeElement;
      if (!(a instanceof HTMLElement) || !body.contains(a)) return null;
      const d = Object.entries(a.dataset).map(([k, v]) => `[data-${k.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}='${CSS.escape(v ?? "")}']`).join("");
      const name = a.getAttribute("name");
      return d || (name ? `[name='${CSS.escape(name)}']` : null);
    })();
    const part = ai ? { reading: readingHtml, trust: trustHtml, models: modelsHtml, errors: errorsHtml }[tab]() : "";
    const html = `${tabs()}<div class="set-models">${part}</div>`;
    if (html === drawn) return;
    drawn = html;
    body.innerHTML = html;
    const again = focusKey ? body.querySelector<HTMLElement>(focusKey) : null;
    if (again) again.focus();
    else if (editing !== null) body.querySelector<HTMLElement>(".ui-editing select")?.focus();
    else if (modelForm !== null) body.querySelector<HTMLElement>("[data-model-form] .ui-field")?.focus();
    else if (form && !focusKey) body.querySelector<HTMLElement>("[data-strategy-form] .ui-field")?.focus();
  };

  // ---- Changing ----

  /** Whether the routes on screen read pictures: a receipt strategy's steps. */
  const vision = (): boolean => section === "receipt";

  /** The routes on screen: the strategy form's steps, or the matching routes. */
  const shownRoutes = (): Route[] => [...(form ? form.steps : (pipelines?.receiptMatching ?? []))];

  /** A strategy's steps change on screen and are sent with Save; matching's routes are sent at once. */
  const saveRoutes = async (routes: Route[]): Promise<void> => {
    editing = null;
    if (form) {
      form.steps = routes;
      return;
    }
    await aiApi.setPipeline("receiptMatching", routes);
    await loadModels();
    hooks.say("");
  };

  /** Sends the strategy form; the server checks the name and the steps. */
  const saveStrategy = async (element: HTMLFormElement): Promise<void> => {
    if (!form || section === "matching") return;
    if (editing !== null) {
      formProblem = "Save or cancel the step being edited first";
      return draw();
    }
    const read = readValues(strategyFields(""), rawValues(element));
    if ("errors" in read) return showErrors(element, read.errors);
    const input = { name: String(read.values.name), logic: read.values.logic as Logic, steps: form.steps };
    try {
      if (form.id) await aiApi.updateStrategy(form.id, input);
      else await aiApi.addStrategy({ ...input, kind: section });
      toast(form.id ? `${input.name} changed` : `${input.name} added`, "ok");
      form = null;
      formProblem = "";
      await loadModels();
    } catch (e) {
      formProblem = errorText(e);
    }
    draw();
  };

  /** What the route editor holds now. */
  const editorDraft = (): Draft => {
    const value = (name: string): string => body.querySelector<HTMLSelectElement>(`[data-route='${name}']`)?.value ?? "";
    const picture = body.querySelector<HTMLInputElement>("[data-route='picture']");
    return { two: value("kind") === "two", ocr: value("ocr"), model: value("model"), picture: picture ? picture.checked : true };
  };

  const editedRoute = (): Route | string => {
    const d = editorDraft();
    if (d.two && !d.ocr) return "Choose the model that transcribes";
    if (!d.model) return "Choose a model";
    return { modelId: d.model, ocrModelId: d.two ? d.ocr : null, withPicture: d.two ? d.picture : true };
  };

  /** The route editor drawn again after its kind or picture changed: which models fit changes. */
  const redrawEditor = (changed: HTMLElement): void => {
    const row = body.querySelector("tr.ui-editing");
    if (!row) return;
    const holder = document.createElement("tbody");
    holder.innerHTML = routeEditor(editorDraft(), vision());
    row.replaceWith(holder.firstElementChild!);
    body.querySelector<HTMLElement>(`[data-route='${changed.dataset.route}']`)?.focus();
  };

  const saveModel = async (form: HTMLFormElement): Promise<void> => {
    const m = modelForm ? (modelOf(modelForm) ?? null) : null;
    const fields = modelFields(m);
    const read = readValues(fields, rawValues(form));
    if ("errors" in read) return showErrors(form, read.errors);
    const v = read.values;
    const input: ModelInput = {
      provider: String(v.provider),
      model: String(v.model),
      baseUrl: v.baseUrl === null ? null : String(v.baseUrl),
      vision: v.vision === "true",
      maxConcurrent: v.maxConcurrent as number | null,
      requestsPerMinute: v.requestsPerMinute as number | null,
      ...(m ? { enabled: v.enabled === "true" } : {}),
    };
    try {
      if (m) await aiApi.updateModel(m.id, input);
      else await aiApi.addModel({ ...input, id: String(v.id) });
      toast(m ? `${m.id} changed` : `${v.id} added`, "ok");
      modelForm = null;
      modelProblem = "";
      await loadModels();
    } catch (e) {
      modelProblem = errorText(e);
    }
    draw();
  };

  const act = async (target: HTMLButtonElement): Promise<void> => {
    const { action, value, index, model, group } = target.dataset;
    const routes = shownRoutes();
    const i = Number(index);
    switch (action) {
      case "tab":
        tab = value as Tab;
        editing = null;
        modelForm = null;
        form = null;
        draw();
        if (tab === "trust" && !trust) await loadTrust();
        if (tab === "errors") await loadErrors();
        break;
      case "section":
        section = value as Section;
        editing = null;
        form = null;
        break;
      case "strategy-add":
        form = { id: null, name: "", logic: "first", steps: [] };
        formProblem = "";
        editing = -1;
        break;
      case "strategy-edit": {
        const s = strategies?.strategies.find((x) => x.id === value);
        if (!s) return;
        form = { id: s.id, name: s.name, logic: s.logic, steps: [...s.steps] };
        formProblem = "";
        editing = null;
        break;
      }
      case "strategy-cancel":
        form = null;
        editing = null;
        break;
      case "strategy-delete": {
        if (!form?.id) return;
        const name = form.name;
        if (!(await confirmDialog(`Delete ${name}?`, "Read ▾ no longer offers it. The readings it made stay.", "Delete"))) return;
        await aiApi.deleteStrategy(form.id);
        form = null;
        editing = null;
        toast(`${name} deleted`, "ok");
        await loadModels();
        break;
      }
      case "route-add":
        editing = -1;
        break;
      case "route-edit":
        editing = i;
        break;
      case "route-cancel":
        editing = null;
        break;
      case "route-save": {
        const r = editedRoute();
        if (typeof r === "string") return hooks.say(r);
        if (editing === -1) routes.push(r);
        else if (editing !== null) routes[editing] = r;
        await saveRoutes(routes);
        break;
      }
      case "route-up":
      case "route-down":
        await saveRoutes(moved(routes, i, action === "route-up" ? -1 : 1));
        break;
      case "route-remove":
        if (!form && !(await confirmDialog(`Remove route ${i + 1}?`, `${routeWords(routes[i])} is no longer tried to match receipts. The models stay.`, "Remove"))) return;
        routes.splice(i, 1);
        await saveRoutes(routes);
        break;
      case "trust-up":
        trust![group!] = moved(trust![group!], i, -1);
        break;
      case "trust-remove":
        trust![group!] = trust![group!].filter((_, j) => j !== i);
        break;
      case "trust-clear":
        trust = {};
        break;
      case "trust-save":
        await aiApi.setTrust(TRUST_TASK, Object.fromEntries(Object.entries(trust!).filter(([, l]) => l.length)));
        await loadTrust();
        toast("Field trust saved", "ok");
        break;
      case "model-add":
        modelForm = "";
        modelProblem = "";
        break;
      case "model-edit":
        modelForm = model!;
        modelProblem = "";
        break;
      case "model-cancel":
        modelForm = null;
        break;
      case "model-delete": {
        const m = modelOf(model!)!;
        if (!(await confirmDialog(`Delete ${m.id}?`, deleteWords(m), "Delete"))) return;
        await aiApi.deleteModel(m.id);
        modelForm = null;
        await loadModels();
        break;
      }
      case "model-test": {
        target.disabled = true;
        tested[model!] = ["busy", "Testing"];
        draw();
        try {
          const r = await aiApi.testModel(model!);
          tested[model!] = r.ok ? ["done", `Answered in ${seconds(r.latencyMs)}`] : ["failed", r.error ?? "No usable answer"];
        } catch (e) {
          tested[model!] = ["failed", errorText(e)];
        }
        break;
      }
      case "try-now":
        target.disabled = true;
        await api.resetModelHealth(model!);
        await loadHealth();
        break;
      default:
        return;
    }
    draw();
  };

  /** Saves reading again; the page shows what the server then holds. */
  const saveReading = async (next: ReceiptReading): Promise<void> => {
    try {
      await aiApi.setReading(next);
      reading = await aiApi.reading();
      hooks.say("");
      toast("Saved", "ok");
    } catch (e) {
      fail(e);
    }
    draw();
  };

  body.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-action]");
    if (!target || target.disabled || target.dataset.action === "page") return;
    act(target).catch((e) => {
      fail(e);
      draw();
    });
  });

  body.addEventListener("change", (event) => {
    const target = event.target as HTMLElement;
    const kind = target.dataset.automatic as ReadKind | undefined;
    if (kind && strategies) {
      const chosen = (target as HTMLSelectElement).value || null;
      aiApi
        .setAutomatic({ ...strategies.automatic, [kind]: chosen })
        .then(async () => {
          await loadModels();
          hooks.say("");
          toast("Saved", "ok");
          draw();
        })
        .catch(fail);
      return;
    }
    if (form && target.closest("[data-strategy-form]") && (target as HTMLSelectElement).name === "logic") {
      form.logic = (target as HTMLSelectElement).value as Logic;
      return draw();
    }
    if (target.matches("[data-route='kind'], [data-route='picture']")) return redrawEditor(target);
    const add = target.dataset.trustAdd;
    if (add && trust) {
      const id = (target as HTMLSelectElement).value;
      if (id) trust[add] = [...(trust[add] ?? []), id];
      return draw();
    }
    const name = target.dataset.filter as keyof ErrorFilter | undefined;
    if (name) {
      const v = (target as HTMLSelectElement).value;
      filter = { ...filter, [name]: v || undefined, page: 0 };
      loadErrors().then(draw, fail);
    }
  });

  // The name typed is kept, so drawing the form again does not lose it.
  body.addEventListener("input", (event) => {
    const target = event.target as HTMLInputElement;
    if (form && target.name === "name" && target.closest("[data-strategy-form]")) form.name = target.value;
  });

  body.addEventListener("submit", (event) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    if (form.matches("[data-model-form]")) void saveModel(form);
    else if (form.matches("[data-strategy-form]")) void saveStrategy(form);
    else if (form.matches("[data-reading-form]") && reading) {
      const n = Number.parseInt(new FormData(form).get("minMissing") as string, 10);
      if (!(n >= 1 && n <= 50)) return hooks.say("Too much is 1 to 50 missing fields or failed checks");
      void saveReading({ ...reading, minMissing: n });
    }
    else if (form.matches("[data-local-form]")) {
      const raw = (new FormData(form).get("unloadAfterSecs") as string).trim();
      const secs = Number(raw);
      if (!/^\d+$/.test(raw) || secs > 3600) return hooks.say("Unload after 0 to 3600 seconds");
      aiApi
        .setLocal({ unloadAfterSecs: secs })
        .then(async () => {
          local = await aiApi.local();
          hooks.say("");
          toast("Saved", "ok");
          draw();
        })
        .catch(fail);
    }
    else if (form.matches("[data-retention]")) {
      const days = Number.parseInt(new FormData(form).get("days") as string, 10);
      if (!(days >= 1 && days <= 365)) return hooks.say("Keep errors 1 to 365 days");
      aiApi
        .setRetention(days)
        .then(async (pruned) => {
          toast(`Kept ${days} days${pruned.errors + pruned.receiptAttempts + pruned.statementAttempts ? `; ${pruned.errors} errors and ${pruned.receiptAttempts + pruned.statementAttempts} failed attempts deleted` : ""}`, "ok");
          hooks.say("");
          await Promise.all([loadErrors(), loadModels()]);
          draw();
        })
        .catch(fail);
    }
  });

  body.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    // The step being edited first, then the form around it.
    if (editing !== null) editing = null;
    else if (modelForm !== null || form !== null) {
      modelForm = null;
      form = null;
    } else return;
    draw();
  });

  const unwire = wirePager(body, {
    turn: (page) => {
      filter = { ...filter, page };
      loadErrors().then(draw, fail);
    },
    resize: (size) => {
      filter = { ...filter, perPage: size, page: 0 };
      loadErrors().then(draw, fail);
    },
    pages: () => Math.max(1, Math.ceil((errors?.total ?? 0) / filter.perPage)),
  });

  draw();
  void load();
  const timer = window.setInterval(() => {
    // Not while something is being typed into: the page would be drawn under it.
    if (editing !== null || modelForm !== null || form !== null) return;
    void loadHealth().then(() => tab !== "errors" && tab !== "trust" && draw());
  }, HEALTH_MS);
  return {
    draw,
    close: () => {
      closed = true;
      window.clearInterval(timer);
      unwire();
    },
  };
}

/** A model's state in a few words: "Ready", "Resting until 21:40". */
function shortHealth(h: ModelStatus): string {
  return healthWords(h).words.replace(/: asked only when no other model answers$/, "");
}

/** How many errors the filters leave, of all kept. */
function countWords(e: ErrorPage): string {
  const all = e.failedCalls + e.failedChecks + e.cleaned;
  return e.total === all ? `${all.toLocaleString()} kept` : `${e.total.toLocaleString()} of ${all.toLocaleString()}`;
}

/** What deleting a model takes with it, or why it cannot be deleted. */
function deleteWords(m: AiModel): string {
  if (m.tasks.length) return `It is used to ${m.tasks.map((t) => taskLabel(t).toLowerCase()).join(", ")}: take it out of those strategies and routes first.`;
  return "Its field trust goes with it; its past readings stay.";
}
