import { formatAddress } from "../../lib/address";
import { button } from "../../ui/parts";
import { escapeHtml } from "../../lib/dom";
import { pairingProblem, serverUrl } from "../../lib/pairing";
import { when } from "../../lib/syncText";
import { mail } from "./mailAccounts";
import { modelsStatus } from "./models";
import { nixNote, nixRow, row, secretRow, secretsNote, strip, type Data, type Secret, type Section, type Ui } from "./rows";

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

/** How many of the phone's backups are kept; saved to the server. */
const backupsStrip = ({ backups }: Data): string => {
  const kept = !backups
    ? "The server's backups could not be read"
    : backups.count
      ? `${backups.count} kept, the newest ${when(backups.newest!)}`
      : "None sent yet";
  return strip(
    "Phone backups",
    "Each time the phone backs up to the server, the backup is kept. Past this many, the oldest are deleted.",
    `<div class="set-row"><span>Keep</span><span><form class="set-retention" data-backup-keep><label><input class="ui-field ui-field-number" type="text" inputmode="numeric" name="count" value="${backups?.keep ?? 30}" aria-label="Backups kept" /> backups</label>${button({ label: "Save", submit: true })}</form><small>${escapeHtml(kept)}. <a href="${formatAddress({ view: "backups", item: null })}">See them</a></small></span><span></span></div>`,
  );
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
          secretRow(syncKey(d, ui)) +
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
      backupsStrip(d) +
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
  html: (d) => {
    const { effective: e } = d.settings;
    const on = e.trading212?.enable ?? false;
    const feed = d.sync?.times?.trading212;
    // Off, a missing key is nothing to act on.
    const keys = t212Secrets(d).map((s) => secretRow({ ...s, optional: !on }));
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

// ---- Models & pipelines ----

/** Drawn by `models.ts`, which loads what it shows. */
const models: Section = {
  title: "Models & pipelines",
  lead: "The strategies that read receipts and statements, and the models they use. Changes apply at once",
  status: (d) => modelsStatus(d.ai, d.health),
  html: () => "",
};

export { sync, mail, models, money };
