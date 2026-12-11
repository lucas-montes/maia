import type { ModelStatus, TaskName } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { pairingProblem, serverUrl } from "../../lib/pairing";
import { when } from "../../lib/syncText";
import { emptyList, type State } from "../../ui/parts";
import { mail } from "./mailAccounts";
import { providerLabel } from "./providers";
import { nixNote, nixRow, option, row, secretRow, secretsNote, strip, type Data, type Secret, type Section, type Ui } from "./rows";

// ---- Sync ----

const syncKey = (d: Data, ui: Ui): Secret => {
  const key = d.sync?.apiKey ?? "";
  return {
    label: "API key",
    key: "sync_api_key",
    isSet: d.settings.secrets.syncApiKey,
    value: key ? (ui.keyShown ? key : "••••••••••••") : undefined,
    buttons: key
      ? [
          { label: ui.keyShown ? "Hide" : "Show", action: "show-key" },
          { label: "Copy", action: "copy", data: { copy: "key" } },
        ]
      : [],
  };
};

const sync: Section = {
  title: "Sync",
  lead: "This computer and your phone",
  status: ({ sync: info, settings: { secrets } }) => {
    if (!info) return { words: "" };
    if (!info.isListening) return { words: "Server is down", state: "failed" };
    if (!secrets.syncApiKey) return { words: "No API key", state: "waiting" };
    return { words: info.times?.phone ? `Phone: ${when(info.times.phone)}` : `Running on port ${info.port}` };
  },
  html: (d, ui) => {
    const { sync: info, settings } = d;
    const e = settings.effective;
    const copy = (name: string) => [{ label: "Copy", action: "copy", data: { copy: name } }];
    const firewall = e.openFirewall === null || e.openFirewall === undefined ? null : e.openFirewall ? "Open on the LAN" : "Closed";
    const phone = info?.times?.phone;
    const stuck = info && pairingProblem(info);
    return (
      strip(
        "Pair a phone",
        "In maia on the phone, open Sync and scan this. It holds the address and the key.",
        stuck ? `<p>${escapeHtml(stuck)}</p>` : `<span class="set-code">${ui.code ? `<img src="${ui.code}" alt="Pairing code to scan with the phone" />` : ""}</span>`,
      ) +
      strip(
        "Or enter it by hand",
        "After replacing the key, pair the phone again.",
        row({ label: "Address", value: info ? serverUrl(info) : "", buttons: info ? copy("address") : [] }) +
          secretRow(syncKey(d, ui), ui) +
          (info?.apiKey ? row({ label: "Both, as JSON", value: "", buttons: copy("payload") }) : ""),
      ) +
      strip(
        "Server",
        "Without it you can look at everything, but save nothing.",
        row({
          label: "Status",
          value: !info ? "Checking" : info.isListening ? "Running" : "Does not answer",
          state: !info ? "busy" : info.isListening ? "done" : "failed",
          hint: phone ? `Phone last synced: ${when(phone)}` : undefined,
          buttons: [{ label: "Check again", action: "check" }],
        }) +
          nixRow("Port", e.port ?? info?.port, "port") +
          nixRow("Firewall", firewall, "openFirewall"),
      ) +
      nixNote +
      secretsNote(d)
    );
  },
};

// ---- Models ----

const TASKS: { id: TaskName; label: string }[] = [
  { id: "receiptOcr", label: "Read receipts" },
  { id: "receiptOcrBetter", label: "Read again when much is missing" },
  { id: "receiptMatching", label: "Match receipts" },
  { id: "statementExtraction", label: "Read statements" },
  { id: "statementExtractionBetter", label: "Read statements again when they do not add up" },
];

/** Only these are known to need one: a server of one's own may not. */
const needsKey = (provider: string): boolean => !["Ollama (local)", "OpenAI-compatible"].includes(provider);

const modelSecrets = ({ settings }: Data): Secret[] =>
  Object.entries(settings.effective.models ?? {}).map(([id, m]) => {
    const provider = providerLabel(m);
    const isSet = settings.secrets.models[id] ?? false;
    return {
      label: id,
      sub: provider,
      key: `models.${id}`,
      isSet,
      optional: !needsKey(provider),
      hint: [m.model, m.vision ? "reads images" : "text only", m.baseUrl && /custom|compatible/.test(provider) ? m.baseUrl : "", m.maxConcurrent ? `${m.maxConcurrent} calls at once` : "", m.requestsPerMinute ? `${m.requestsPerMinute} a minute` : ""].filter(Boolean).join(", "),
      model: id,
      buttons: isSet || !needsKey(provider) ? [{ label: "Test", action: "test", data: { model: id } }] : [],
    };
  });

/** Assigned to a task, and cannot work: not declared, or without its key. */
export function brokenModels(d: Data): string[] {
  const secrets = new Map(modelSecrets(d).map((s) => [s.label, s]));
  const used = new Set(TASKS.flatMap((t) => d.settings.effective.tasks?.[t.id] ?? []));
  return [...used].filter((id) => {
    const s = secrets.get(id);
    return !s || (!s.isSet && !s.optional);
  });
}

const clock = (ms: number): string => new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

/** A model's state right now, in words. */
export function healthWords(h: ModelStatus): { words: string; state: State; hint: string } {
  const calls = `${h.inFlight} of ${h.maxConcurrent} call${h.maxConcurrent === 1 ? "" : "s"} at once${h.requestsPerMinute ? `, at most ${h.requestsPerMinute} a minute` : ""}`;
  const why = [h.failure?.replace(/_/g, " "), h.lastError].filter(Boolean).join(": ");
  if (h.state === "disabled") return { words: "Key refused: asked only when no other model answers", state: "failed", hint: [why, "A new key in the secrets file brings it back after a restart."].filter(Boolean).join(". ") };
  if (!h.available && h.coolingUntil) return { words: `Resting until ${clock(h.coolingUntil)}: asked only when no other model answers`, state: "waiting", hint: why };
  return { words: h.inFlight ? `Reading, ${calls}` : "Ready", state: "done", hint: h.inFlight ? "" : calls };
}

const healthStrip = (d: Data): string => {
  if (d.health === undefined) return "";
  if (d.health === null) return strip("Right now", "", `<p class="ui-state-waiting">The server does not answer.</p>`);
  const rows = d.health.map((h) => {
    const { words, state, hint } = healthWords(h);
    return row({ label: h.modelId, sub: h.model, value: words, state, hint, buttons: h.available ? [] : [{ label: "Try now", action: "try-now", data: { model: h.modelId } }] });
  });
  return strip("Right now", "A model that keeps failing rests for a while, longer each time, and a restart remembers it.", rows.join(""));
};

const modelsSection: Section = {
  title: "Models",
  lead: "They read receipts and statements",
  status: (d) => {
    const n = modelSecrets(d).length;
    const broken = brokenModels(d);
    if (broken.length) return { words: broken.length === 1 ? `${broken[0]} cannot be used yet` : `${broken.length} cannot be used yet`, state: "waiting" };
    const resting = (d.health ?? []).filter((h) => !h.available);
    if (resting.length) return { words: resting.length === 1 ? `${resting[0].modelId} is resting` : `${resting.length} resting`, state: "waiting" };
    return { words: n === 0 ? "None" : n === 1 ? "1 model" : `${n} models` };
  },
  html: (d, ui) => {
    const all = modelSecrets(d);
    if (!all.length) return emptyList("No models", "Declare them in Nix, under services.maia.models, and put their keys in the secrets file.");
    const declared = new Set(all.map((s) => s.label));
    const broken = brokenModels(d);
    const jobs = TASKS.map(({ id, label }) => {
      const chain = (d.settings.effective.tasks?.[id] ?? []).map(
        (m) => `<li${broken.includes(m) ? ` class="ui-state-${declared.has(m) ? "waiting" : "failed"}" title="${declared.has(m) ? "Has no key" : "Not declared"}"` : ""}>${escapeHtml(m)}${declared.has(m) ? "" : " (not declared)"}</li>`,
      );
      return `<div class="set-row"><span>${label}</span>${chain.length ? `<ol class="set-chain">${chain.join("")}</ol>` : `<span class="ui-state-busy">Off: no model</span>`}<span class="ui-actions">${option(`tasks.${id}`)}</span></div>`;
    });
    return (
      strip("What they do", "Tried from left to right until one answers. Reading receipts needs models that read images.", jobs.join("")) +
      strip(
        "Reading again",
        "A reading that misses too much is read again by the models above; both readings are kept for comparing on the receipt's page.",
        nixRow("When", { auto: "At once", button: "From the receipt's page", off: "Never" }[d.settings.effective.receiptOcr?.escalate ?? "auto"], "receiptOcr.escalate") +
          nixRow("Too much is", `${d.settings.effective.receiptOcr?.minMissing ?? 3} missing fields or failed checks, or a missing total, date, currency or shop`, "receiptOcr.minMissing"),
      ) +
      healthStrip(d) +
      strip("Models", "Declared in Nix. Their keys are in the secrets file.", all.map((s) => secretRow(s, ui)).join("")) +
      nixNote +
      secretsNote(d)
    );
  },
};

// ---- Money imports ----

const t212Secrets = ({ settings: { secrets } }: Data): Secret[] => [
  { label: "API key", key: "trading212.api_key", isSet: secrets.trading212Key },
  { label: "API secret", key: "trading212.api_secret", isSet: secrets.trading212Secret },
];

const money: Section = {
  title: "Money imports",
  lead: "Where transactions come from",
  status: ({ settings: { effective, secrets }, sync: info }) => {
    if (!effective.trading212?.enable) return { words: "Trading 212 is off" };
    if (!secrets.trading212Key || !secrets.trading212Secret) return { words: "Trading 212 has no key", state: "waiting" };
    if (info?.times?.trading212.error) return { words: "Trading 212 failed", state: "failed" };
    return { words: "Trading 212 is on" };
  },
  html: (d, ui) => {
    const { effective: e } = d.settings;
    const on = e.trading212?.enable ?? false;
    const feed = d.sync?.times?.trading212;
    // Off, a missing key is nothing to act on.
    const keys = t212Secrets(d).map((s) => secretRow({ ...s, optional: !on }, ui));
    const last = on && feed ? row({ label: "Last sync", value: feed.error ? "Failed" : feed.lastAt ? when(feed.lastAt) : "Not yet", state: feed.error ? "failed" : undefined, hint: feed.error ?? undefined }) : "";
    const { environment, lookbackDays } = e.trading212 ?? {};
    return (
      strip(
        "Trading 212",
        "Read from your account.",
        keys.join("") +
          last +
          nixRow("Read the account", on ? "Yes" : "No", "trading212.enable") +
          nixRow("Environment", environment && environment[0].toUpperCase() + environment.slice(1), "trading212.environment") +
          nixRow("Look back", lookbackDays && `${lookbackDays} days`, "trading212.lookbackDays"),
      ) +
      strip(
        "Statements",
        "Files named for their source, such as firstrade-2026-11.csv, are picked up from the intake folder. Others are left alone, so it can be your downloads.",
        nixRow("Intake folder", e.statementsIntakeDir ?? "Off", "statementsIntakeDir") +
          nixRow("Statements folder", e.statementsRoot, "statementsRoot", "Holds the dump, staged, parsed, discarded and failed folders") +
          nixRow("Base currency", e.baseCurrency, "baseCurrency"),
      ) +
      nixNote +
      secretsNote(d)
    );
  },
};

// ---- Storage ----

/** `appearanceFile` is known to the page, not to the server. */
export const storage = (appearanceFile: () => string): Section => ({
  title: "Storage",
  lead: "Where everything is kept",
  status: ({ settings }) => ({ words: settings.effective.dataDir ?? "Module default" }),
  html: ({ settings: { effective: e, secretsFile } }) =>
    strip("Data", "", nixRow("Data folder", e.dataDir, "dataDir") + nixRow("Database", e.database, "dataDir")) +
    strip(
      "Files",
      "",
      nixRow("Receipt archive", e.archiveDir, "archiveDir", "Pictures of confirmed receipts") +
        nixRow("Notes", e.notesDir, "notesDir", "A Markdown copy of each note") +
        nixRow("Exercise media", e.mediaDir, "mediaDir") +
        nixRow("First exercises", e.seedDir ?? "Off", "seedDir", "Only read when there are no exercises yet"),
    ) +
    strip("Yours", "", nixRow("Secrets", secretsFile, "secretsFile", "Edited by hand") + (appearanceFile() ? row({ label: "Colors", value: appearanceFile(), hint: "Saved from this app" }) : "")) +
    nixNote,
});

export { sync, mail, modelsSection as models, money };
