import type { SecretFlags, TaskName } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { pairingProblem, serverUrl } from "../../lib/pairing";
import { when } from "../../lib/syncText";
import { button, emptyList, notice } from "../../ui/parts";
import { mail } from "./mailAccounts";
import { providerLabel } from "./providers";
import { nixNote, nixRow, option, row, secretRow, strip, type Data, type Secret, type Section, type Ui } from "./rows";

// ---- Sync ----

const syncKey = (d: Data, ui?: Ui): Secret => {
  const { secrets } = d.settings;
  const key = d.sync?.apiKey ?? "";
  return {
    id: "syncApiKey",
    label: "API key",
    isSet: secrets.syncApiKey || secrets.syncApiKeyFromNix,
    value: key ? (ui?.keyShown ? key : "••••••••••••") : undefined,
    buttons: key
      ? [
          { label: ui?.keyShown ? "Hide" : "Show", action: "show-key" },
          { label: "Copy", action: "copy", data: { copy: "key" } },
        ]
      : [],
    editButtons: [{ label: "Generate", action: "generate" }],
    patch: (syncApiKey) => ({ syncApiKey }),
  };
};

const sync: Section = {
  title: "Sync",
  lead: "This computer and your phone",
  status: ({ sync: info, settings: { secrets } }) => {
    if (!info) return { words: "" };
    if (!info.isListening) return { words: "Server is down", state: "failed" };
    if (!secrets.syncApiKey && !secrets.syncApiKeyFromNix) return { words: "No API key", state: "waiting" };
    return { words: info.times?.phone ? `Phone: ${when(info.times.phone)}` : `Running on port ${info.port}` };
  },
  secrets: (d) => [syncKey(d)],
  html: (d, ui) => {
    const { sync: info, settings } = d;
    const e = settings.effective;
    const copy = (name: string) => [{ label: "Copy", action: "copy", data: { copy: name } }];
    const firewall = e.openFirewall === null || e.openFirewall === undefined ? null : e.openFirewall ? "Open on the LAN" : "Closed";
    const phone = info?.times?.phone;
    const stuck = info && pairingProblem(info);
    return (
      (settings.secrets.syncApiKeyFromNix
        ? notice("The running key still comes from an older Nix configuration, and the next rebuild drops it. Save it here first, or a new one, then pair the phone again.")
        : "") +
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
      nixNote
    );
  },
};

// ---- Models ----

const TASKS: { id: TaskName; label: string }[] = [
  { id: "receiptOcr", label: "Read receipts" },
  { id: "receiptMatching", label: "Match receipts" },
  { id: "statementExtraction", label: "Read statements" },
];

/** Only these are known to need one: a server of one's own may not. */
const needsKey = (provider: string): boolean => !["Ollama (local)", "OpenAI-compatible"].includes(provider);

const modelSecrets = ({ settings }: Data): Secret[] =>
  Object.entries(settings.effective.models ?? {}).map(([id, m]) => {
    const provider = providerLabel(m);
    const test = { label: "Test", action: "test", data: { model: id } };
    const isSet = settings.secrets.models[id] ?? false;
    return {
      id: `model:${id}`,
      label: id,
      sub: provider,
      isSet,
      optional: !needsKey(provider),
      hint: [m.model, m.vision ? "reads images" : "text only", m.baseUrl && /custom|compatible/.test(provider) ? m.baseUrl : ""].filter(Boolean).join(", "),
      model: id,
      buttons: isSet || !needsKey(provider) ? [test] : [],
      editButtons: [test],
      patch: (key) => ({ models: { [id]: key } }),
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

const modelsSection: Section = {
  title: "Models",
  lead: "They read receipts and statements",
  status: (d) => {
    const n = modelSecrets(d).length;
    const broken = brokenModels(d);
    if (broken.length) return { words: broken.length === 1 ? `${broken[0]} cannot be used yet` : `${broken.length} cannot be used yet`, state: "waiting" };
    return { words: n === 0 ? "None" : n === 1 ? "1 model" : `${n} models` };
  },
  secrets: modelSecrets,
  html: (d, ui) => {
    const all = modelSecrets(d);
    if (!all.length) return emptyList("No models", "Declare them in Nix, under services.maia.models. Their keys are saved here.");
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
      strip("Models", "Declared in Nix. Only their keys are saved here.", all.map((s) => secretRow(s, ui)).join("")) +
      nixNote
    );
  },
};

// ---- Money imports ----

const t212Secrets = ({ settings: { secrets } }: Data): Secret[] => [
  { id: "trading212Key", label: "API key", isSet: secrets.trading212Key, patch: (trading212Key) => ({ trading212Key }) },
  { id: "trading212Secret", label: "API secret", isSet: secrets.trading212Secret, patch: (trading212Secret) => ({ trading212Secret }) },
];

const hasAny = (s: SecretFlags): boolean => s.trading212Key || s.trading212Secret;

const money: Section = {
  title: "Money imports",
  lead: "Where transactions come from",
  status: ({ settings: { effective, secrets }, sync: info }) => {
    if (!effective.trading212?.enable) return { words: "Trading 212 is off" };
    if (!secrets.trading212Key || !secrets.trading212Secret) return { words: "Trading 212 has no key", state: "waiting" };
    if (info?.times?.trading212.error) return { words: "Trading 212 failed", state: "failed" };
    return { words: "Trading 212 is on" };
  },
  secrets: t212Secrets,
  html: (d, ui) => {
    const { effective: e, secrets } = d.settings;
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
          nixRow("Look back", lookbackDays && `${lookbackDays} days`, "trading212.lookbackDays") +
          (hasAny(secrets) ? `<div class="ui-actions set-more">${button({ label: "Clear the credentials", kind: "danger", action: "clear-trading212" })}</div>` : ""),
      ) +
      strip(
        "Statements",
        "Files named for their source, such as firstrade-2026-11.csv, are picked up from the intake folder. Others are left alone, so it can be your downloads.",
        nixRow("Intake folder", e.statementsIntakeDir ?? "Off", "statementsIntakeDir") +
          nixRow("Statements folder", e.statementsRoot, "statementsRoot", "Holds the dump, staged, parsed, discarded and failed folders") +
          nixRow("Base currency", e.baseCurrency, "baseCurrency"),
      ) +
      nixNote
    );
  },
};

// ---- Storage ----

/** `appearanceFile` is known to the page, not to the server. */
export const storage = (appearanceFile: () => string): Section => ({
  title: "Storage",
  lead: "Where everything is kept",
  status: ({ settings }) => ({ words: settings.effective.dataDir ?? "Module default" }),
  html: ({ settings: { effective: e, overlayFile } }) =>
    strip("Data", "", nixRow("Data folder", e.dataDir, "dataDir") + nixRow("Database", e.database, "dataDir")) +
    strip(
      "Files",
      "",
      nixRow("Receipt archive", e.archiveDir, "archiveDir", "Pictures of confirmed receipts") +
        nixRow("Notes", e.notesDir, "notesDir", "A Markdown copy of each note") +
        nixRow("Exercise media", e.mediaDir, "mediaDir") +
        nixRow("First exercises", e.seedDir ?? "Off", "seedDir", "Only read when there are no exercises yet"),
    ) +
    strip("Saved from this app", "", (appearanceFile() ? row({ label: "Colors", value: appearanceFile() }) : "") + row({ label: "Keys", value: overlayFile })) +
    nixNote,
});

export { sync, mail, modelsSection as models, money };
