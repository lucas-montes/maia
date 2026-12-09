import type { MailAccounts, SettingsData } from "../../lib/api";
import { formatAddress } from "../../lib/address";
import { appearanceAtom, chosenPalette } from "../../lib/appearance";
import { el } from "../../lib/dom";
import { syncAtom } from "../../lib/stores";
import { errorText, linkList, problem } from "../../ui/parts";
import { mountAppearance } from "./appearance";
import { loadMailAccounts, mailSummary, mountMailAccounts } from "./mailAccounts";
import { handleRestartCopy, models, mountSection, readSettings, restartNotice, SECTIONS } from "./sections";

/**
 * Settings: a list of sections, each with a page of its own.
 *
 * Everything that is not a secret is set under `services.maia` in the host's
 * NixOS configuration and only shown here, as running. Saved from here are the
 * secrets (to the per-user overlay) and the colors (to a file of their own).
 */
export function mount(root: HTMLElement, item: string | null): () => void {
  handleRestartCopy(root);
  if (item === "appearance") return mountAppearance(root);
  if (item === "mail") return mountMailAccounts(root);
  if (item !== null) return mountSection(root, item);

  const view = el(`
    <div class="ui-page">
      <header class="ui-head"><h1>Settings</h1></header>
      ${restartNotice()}
      <div data-slot="problem"></div>
      <div data-slot="links"></div>
    </div>`);
  root.replaceChildren(view);
  let data: SettingsData | null = null;
  let mail: MailAccounts | null = null;

  const render = (): void => {
    const rows = [
      { id: "appearance", title: "Appearance", summary: appearanceSummary() },
      { id: "mail", title: "Mail accounts", summary: mailSummary(mail) },
      ...Object.entries(SECTIONS).map(([id, s]) => ({ id, title: s.title, summary: data ? summaries[id](data) : "" })),
    ];
    view.querySelector("[data-slot='links']")!.innerHTML = linkList(rows.map((r) => ({ ...r, href: formatAddress({ view: "settings", item: r.id }) })));
  };

  render();
  readSettings()
    .then((d) => {
      data = d;
      render();
    })
    .catch((e) => {
      view.querySelector("[data-slot='problem']")!.innerHTML = problem(`Could not read the settings: ${errorText(e)}`);
    });
  // Without an answer the line stays empty: the Server line says why.
  loadMailAccounts()
    .then((m) => {
      mail = m;
      render();
    })
    .catch(() => {});
  const unsubs = [syncAtom.listen(render), appearanceAtom.listen(render)];
  return () => unsubs.forEach((unsub) => unsub());
}

function appearanceSummary(): string {
  const { appearance } = appearanceAtom.get();
  const dark = chosenPalette(appearance, "dark").name;
  const light = chosenPalette(appearance, "light").name;
  return { system: `Follows the system: ${dark} or ${light}`, dark: `Dark: ${dark}`, light: `Light: ${light}` }[appearance.mode];
}

const summaries: Record<string, (d: SettingsData) => string> = {
  server: (d) => {
    const listening = syncAtom.get().info?.isListening;
    const key = d.secrets.syncApiKey || d.secrets.syncApiKeyFromNix ? "" : ", no API key";
    return `${listening ? "Running" : "Not answering"} on port ${d.effective.port ?? syncAtom.get().info?.port ?? "?"}${key}`;
  },
  models: (d) => {
    const ids = Object.keys(models(d));
    return ids.length ? ids.join(", ") : "None";
  },
  tasks: (d) => {
    const on = Object.values(d.effective.tasks ?? {}).filter((ids) => ids?.length).length;
    return on ? `${on} of 3 have a model` : "No model assigned";
  },
  statements: (d) => d.effective.statementsRoot ?? "Module default",
  trading212: (d) => (d.effective.trading212?.enable ? `On, ${d.secrets.trading212Key && d.secrets.trading212Secret ? "with" : "without"} credentials` : "Off"),
  storage: (d) => d.effective.dataDir ?? "Module default",
};

