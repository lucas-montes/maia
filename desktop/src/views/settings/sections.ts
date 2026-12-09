import { api, type ModelSettings, type SecretsPatch, type SettingsData, type TaskName } from "../../lib/api";
import { escapeHtml } from "../../lib/dom";
import { syncAtom } from "../../lib/stores";
import type { Field, Values } from "../../ui/form";
import { mountItemPage, type ItemPage } from "../../ui/itemPage";
import { button, emptyList, errorText, notice, section, stateLabel } from "../../ui/parts";
import { providerLabel } from "./providers";

const RESTART = "sudo systemctl restart maia";

/** A secret was saved, which the running server has not read yet. */
let restartNeeded = false;

export function restartNotice(): string {
  return restartNeeded
    ? notice(`<span>Secrets saved. They take effect after <code>${RESTART}</code> and reopening this app.</span>${button({ label: "Copy the command", action: "copy-restart" })}`)
    : "";
}

/** Makes the notice's button work anywhere under `root`. */
export function handleRestartCopy(root: HTMLElement): void {
  root.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-action='copy-restart']");
    if (!target) return;
    void navigator.clipboard.writeText(RESTART).then(() => {
      target.textContent = "Copied";
    });
  });
}

export async function readSettings(): Promise<SettingsData> {
  const res = await api.readSettings();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  return res.data;
}

async function saveSecrets(patch: SecretsPatch): Promise<void> {
  if (Object.keys(patch).length === 0) return;
  const res = await api.saveSecrets(patch);
  if (!res.success) throw new Error(res.error ?? "the file could not be written");
  restartNeeded = true;
}

export function models(d: SettingsData): Record<string, ModelSettings> {
  return (d.effective.models ?? {}) as Record<string, ModelSettings>;
}

// ---- Pieces ----

type NixRow = [label: string, value: unknown, option: string, hint?: string];

/** Running values, each with the option that sets it. */
function nixFacts(rows: NixRow[], missing = "Module default"): string {
  return `<dl class="ui-facts">${rows
    .map(([label, value, option, hint]) => {
      const shown = value === null || value === undefined || value === "" ? missing : String(value);
      return `<dt>${escapeHtml(label)}<small>${escapeHtml(option)}</small></dt><dd>${escapeHtml(shown)}${hint ? `<small>${escapeHtml(hint)}</small>` : ""}</dd>`;
    })
    .join("")}</dl>`;
}

const NIX = "Set in Nix, under services.maia";

function secretFacts(rows: [label: string, isSet: boolean, none?: string][]): string {
  return `<dl class="ui-facts">${rows
    .map(([label, isSet, none]) => `<dt>${escapeHtml(label)}</dt><dd>${isSet ? stateLabel("done", "Set") : stateLabel("busy", none ?? "Not set")}</dd>`)
    .join("")}</dl>`;
}

function secretField(name: string, label: string, isSet: boolean, more: Partial<Field> = {}): Field {
  return { name, label, type: "password", placeholder: isSet ? "Leave empty to keep it" : "Not set", ...more };
}

const text = (v: Values, name: string): string | undefined => (v[name] as string | null) ?? undefined;

function randomKey(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(24)), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Sends one tiny request to a model, with a key typed but not saved yet if
 *  there is one, and says beside the button how it went. */
async function testModel(d: SettingsData, target: HTMLButtonElement, apiKey?: string): Promise<void> {
  const id = target.dataset.model!;
  const m = models(d)[id];
  const result = target.closest("form, .ui-details")!.querySelector<HTMLElement>(`[data-result='${CSS.escape(id)}']`);
  const say = (state: "done" | "failed" | "busy", words: string): void => {
    if (result) result.innerHTML = stateLabel(state, words);
  };
  target.disabled = true;
  say("busy", "Testing");
  try {
    const res = await api.testModel({ id, provider: m.provider, baseUrl: m.baseUrl, model: m.model, apiKey });
    if (!res.success || !res.data) throw new Error(res.error ?? "the test failed");
    if (res.data.ok) say("done", `Answered in ${res.data.latencyMs} ms`);
    else say("failed", res.data.error ?? "No usable answer");
  } catch (e) {
    say("failed", errorText(e));
  } finally {
    target.disabled = false;
  }
}

const TASKS: { id: TaskName; label: string; hint: string }[] = [
  { id: "receiptOcr", label: "Read receipts", hint: "From their pictures, so only models that read images." },
  { id: "receiptMatching", label: "Match receipts", hint: "Proposes the store, transaction and products of a receipt." },
  { id: "statementExtraction", label: "Read statements", hint: "Takes the activity table out of Firstrade PDFs." },
];

// ---- Sections ----

interface Section extends Pick<ItemPage<SettingsData>, "details" | "onDetails" | "form"> {
  title: string;
}

export const SECTIONS: Record<string, Section> = {
  server: {
    title: "Server",
    details: (d) => {
      const { info } = syncAtom.get();
      const { secrets, effective: e } = d;
      const firewall = e.openFirewall === null || e.openFirewall === undefined ? null : e.openFirewall ? "Open on the LAN" : "Closed";
      return (
        section("Secrets", secretFacts([["Sync API key", secrets.syncApiKey || secrets.syncApiKeyFromNix]])) +
        section(NIX, nixFacts([["Port", e.port ?? info?.port, "port"], ["Firewall", firewall, "openFirewall"]])) +
        (secrets.syncApiKeyFromNix
          ? notice("The running key still comes from an older Nix configuration, and the next rebuild drops it. Save it here first, or a new one, then update the phone.")
          : "")
      );
    },
    form: {
      fields: (d) => [
        secretField("syncApiKey", "Sync API key", d!.secrets.syncApiKey || d!.secrets.syncApiKeyFromNix, {
          hint: "Changing it unpairs the phone until you enter the new key there.",
          button: { label: "Generate", action: "generate" },
        }),
      ],
      onForm: (form) => {
        form.querySelector("[data-action='generate']")?.addEventListener("click", () => {
          const input = form.querySelector<HTMLInputElement>("[name='syncApiKey']")!;
          input.value = randomKey();
          // Shown, so it can be copied to the phone.
          input.type = "text";
          input.select();
        });
      },
      save: async (v) => {
        const syncApiKey = text(v, "syncApiKey");
        await saveSecrets(syncApiKey ? { syncApiKey } : {});
        return "server";
      },
    },
  },

  models: {
    title: "Models",
    details: (d) => {
      const all = Object.entries(models(d));
      if (!all.length) return emptyList("No models", "Declare them in Nix, under services.maia.models. Their keys are saved here.");
      return all
        .map(([id, m]) => {
          const provider = providerLabel(m);
          const keySet = d.secrets.models[id] ?? false;
          return section(
            id,
            `<dl class="ui-facts">
              <dt>Provider</dt><dd>${escapeHtml(provider)}${m.baseUrl ? `<small>${escapeHtml(m.baseUrl)}</small>` : ""}</dd>
              <dt>Model</dt><dd>${escapeHtml(m.model)}</dd>
              <dt>Reads images</dt><dd>${m.vision ? "Yes" : "No"}</dd>
              <dt>API key</dt><dd>${keySet ? stateLabel("done", "Set") : stateLabel("busy", provider === "Ollama (local)" ? "None needed" : "Not set")}</dd>
            </dl><span data-result="${escapeHtml(id)}" aria-live="polite"></span>`,
            button({ label: "Test", action: "test", data: { model: id } }),
          );
        })
        .join("");
    },
    onDetails: (element, d) => {
      element.addEventListener("click", (event) => {
        const target = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action='test']");
        if (target) void testModel(d, target);
      });
    },
    form: {
      fields: (d) =>
        Object.keys(d ? models(d) : {}).map((id) =>
          secretField(`key:${id}`, `API key of ${id}`, d!.secrets.models[id] ?? false, { button: { label: "Test", action: "test", data: { model: id } } }),
        ),
      onForm: (form, d) => {
        form.querySelectorAll<HTMLButtonElement>("[data-action='test']").forEach((target) => {
          const id = target.dataset.model!;
          const result = document.createElement("span");
          result.dataset.result = id;
          result.setAttribute("aria-live", "polite");
          target.closest(".ui-labelled")!.append(result);
          target.addEventListener("click", () => {
            const typed = form.querySelector<HTMLInputElement>(`[name='${CSS.escape(`key:${id}`)}']`)!.value.trim();
            void testModel(d!, target, typed || undefined);
          });
        });
      },
      save: async (v) => {
        const keys = Object.entries(v).filter((entry): entry is [string, string] => typeof entry[1] === "string");
        await saveSecrets(keys.length ? { models: Object.fromEntries(keys.map(([name, key]) => [name.slice("key:".length), key])) } : {});
        return "models";
      },
    },
  },

  tasks: {
    title: "Model use",
    details: (d) =>
      TASKS.map((task) => {
        const ids = d.effective.tasks?.[task.id] ?? [];
        const rows = ids.map((id, i) => `<dt>${i + 1}. ${escapeHtml(id)}</dt><dd>${models(d)[id] ? "" : stateLabel("failed", "Not declared")}</dd>`);
        return section(
          task.label,
          `<span class="ui-note">${escapeHtml(task.hint)} ${ids.length > 1 ? "Tried in this order until one answers." : ""}</span>
          <dl class="ui-facts">${rows.join("") || `<dt>Off</dt><dd>No model assigned</dd>`}</dl>
          <span class="ui-note">services.maia.tasks.${task.id}</span>`,
        );
      }).join(""),
    form: null,
  },

  statements: {
    title: "Statements",
    details: ({ effective: e }) =>
      section(
        NIX,
        nixFacts([
          ["Statements folder", e.statementsRoot, "statementsRoot", "Holds the dump, staged, parsed, discarded and failed folders."],
          ["Intake folder", e.statementsIntakeDir ?? "Off", "statementsIntakeDir", "Exports named for their source, such as firstrade-2026-11.csv, are picked up from here. Other files are left alone, so it can be your downloads folder."],
          ["Base currency", e.baseCurrency, "baseCurrency"],
        ]),
      ),
    form: null,
  },

  trading212: {
    title: "Trading 212",
    details: ({ effective: e, secrets }) =>
      section("Secrets", secretFacts([["API key", secrets.trading212Key], ["API secret", secrets.trading212Secret]])) +
      section(
        NIX,
        nixFacts([
          ["Read the account", e.trading212?.enable ? "Yes" : "No", "trading212.enable"],
          ["Environment", e.trading212?.environment, "trading212.environment"],
          ["Days to look back", e.trading212?.lookbackDays, "trading212.lookbackDays"],
        ]),
      ),
    form: {
      fields: (d) => [
        secretField("key", "API key", d!.secrets.trading212Key),
        secretField("secret", "API secret", d!.secrets.trading212Secret),
      ],
      save: async (v) => {
        const [trading212Key, trading212Secret] = [text(v, "key"), text(v, "secret")];
        await saveSecrets({ ...(trading212Key ? { trading212Key } : {}), ...(trading212Secret ? { trading212Secret } : {}) });
        return "trading212";
      },
      remove: {
        label: "Clear the credentials",
        when: (d) => d.secrets.trading212Key || d.secrets.trading212Secret,
        consequence: () => "The account is not read again until you save new ones. What was imported stays.",
        run: () => saveSecrets({ trading212Key: null, trading212Secret: null }),
      },
    },
  },

  storage: {
    title: "Storage",
    details: ({ effective: e, overlayFile }) =>
      section(
        NIX,
        nixFacts([
          ["Data folder", e.dataDir, "dataDir"],
          ["Database", e.database, "dataDir"],
          ["Exercise media", e.mediaDir, "mediaDir"],
          ["Notes", e.notesDir, "notesDir", "Notes are also written here as Markdown."],
          ["Receipt archive", e.archiveDir, "archiveDir", "Pictures of confirmed receipts are moved here."],
          ["First exercises", e.seedDir ?? "Off", "seedDir", "Only read when there are no exercises yet."],
        ]),
      ) + section("Saved from this app", `<dl class="ui-facts"><dt>Secrets</dt><dd>${escapeHtml(overlayFile)}</dd></dl>`),
    form: null,
  },
};

export function mountSection(root: HTMLElement, id: string): () => void {
  const s: Section | undefined = Object.keys(SECTIONS).includes(id) ? SECTIONS[id] : undefined;
  return mountItemPage<SettingsData>(root, id, {
    view: "settings",
    list: "Settings",
    noun: "section",
    note: "Set in Nix",
    load: async () => (s ? readSettings() : null),
    title: () => s?.title ?? "",
    details: (d) => s!.details(d),
    above: restartNotice,
    onDetails: s?.onDetails,
    form: s?.form ?? null,
  });
}
