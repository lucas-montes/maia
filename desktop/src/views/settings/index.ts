import { formatAddress } from "../../lib/address";
import { aiApi, type AiModels } from "../../lib/aiSetup";
import { api, type MailAccounts, type ModelStatus, type SettingsData } from "../../lib/api";
import { appearanceAtom, chosenPalette } from "../../lib/appearance";
import { el, escapeHtml } from "../../lib/dom";
import { confirmDialog } from "../../lib/overlay";
import { pairingCode, pairingPayload, pairingProblem, serverUrl } from "../../lib/pairing";
import { toast } from "../../lib/overlay";
import { syncAtom } from "../../lib/stores";
import { loadBackupsInfo, setBackupsKept, type BackupsInfo } from "../backups";
import { emptyList, errorText, problem } from "../../ui/parts";
import { mountAppearance } from "./appearance";
import { loadMailAccounts, signIn, unwrap } from "./mailAccounts";
import { mountModels } from "./models";
import type { Data, Section, Status, Ui } from "./rows";
import { mail, models, money, storage, sync } from "./sections";

const CHECK_MS = 10_000;

/** In the list's order; the first opens when the address names none. */
const SECTIONS: Record<string, Section | null> = {
  sync,
  // Drawn by a module of its own: it works without the server's settings.
  appearance: null,
  mail,
  models,
  money,
  storage: storage(() => appearanceAtom.get().path),
};

// Kept between visits and sections, so a page is there at once.
let settings: SettingsData | null = null;
let accounts: MailAccounts | null = null;
/** Each model's health; undefined until asked, null when the server did not answer. */
let health: ModelStatus[] | null | undefined;
/** The models; undefined until asked, null when the server did not answer. */
let ai: AiModels | null | undefined;
/** A section was chosen in the list, which is drawn anew: keep the focus there. */
let fromList = false;

function appearanceStatus(): Status {
  const { appearance } = appearanceAtom.get();
  const dark = chosenPalette(appearance, "dark").name;
  const light = chosenPalette(appearance, "light").name;
  return { words: { system: `${dark} or ${light}, like the system`, dark: `Dark: ${dark}`, light: `Light: ${light}` }[appearance.mode] };
}

/**
 * Settings: the sections on the left, the open one beside them.
 *
 * Everything that is not a secret is set under `services.maia` in the host's
 * NixOS configuration, and the secrets in a file edited by hand; both are only
 * shown here. Saved from here are the colors, to a file of their own.
 */
export function mount(root: HTMLElement, item: string | null): () => void {
  const id = item ?? Object.keys(SECTIONS)[0];
  const known = Object.keys(SECTIONS).includes(id);
  const section = known ? SECTIONS[id] : null;
  const title = section?.title ?? (known ? "Appearance" : "Not found");
  const view = el(`
    <div class="set-page">
      <nav class="set-nav" aria-label="Settings"><h1>Settings</h1><div data-slot="list"></div></nav>
      <div class="set-main">
        <header><h2>${title}</h2><span class="ui-note">${escapeHtml(section?.lead ?? (known ? "Saved as you choose" : ""))}</span></header>
        <div data-slot="problem"></div>
        <div data-slot="body"></div>
      </div>
    </div>`);
  root.replaceChildren(view);
  const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
  const body = slot("body");

  const ui: Ui = { keyShown: false, waiting: null, code: "" };
  let closed = false;
  let drawn = "";
  let listed = "";

  let backups: BackupsInfo | null = null;
  const data = (): Data | null => settings && { settings, sync: syncAtom.get().info, mail: accounts, health, ai, backups };
  const say = (failure: string): void => {
    slot("problem").innerHTML = problem(failure);
  };

  // ---- Drawing ----

  const drawList = (): void => {
    const d = data();
    const html = Object.entries(SECTIONS)
      .map(([key, s]) => {
        const { words, state }: Status = s ? (d ? s.status(d) : { words: "" }) : appearanceStatus();
        return `<a href="${formatAddress({ view: "settings", item: key })}"${key === id ? ` aria-current="page"` : ""}><span>${s?.title ?? "Appearance"}</span><small${state ? ` class="ui-state-${state}"` : ""}>${escapeHtml(words)}</small></a>`;
      })
      .join("");
    if (html === listed) return;
    listed = html;
    const hadFocus = slot("list").contains(document.activeElement) || fromList;
    fromList = false;
    slot("list").innerHTML = html;
    if (hadFocus) slot("list").querySelector<HTMLElement>("[aria-current]")?.focus();
  };

  /** Redraws what changed, or everything when `force`. */
  const draw = (force = false): void => {
    if (closed) return;
    drawList();
    const d = data();
    // Models & pipelines draws itself.
    if (!section || !d || section === models) return;
    if (section === sync && d.sync && !pairingProblem(d.sync)) ui.code = pairingCode(d.sync, draw);
    const html = section.html(d, ui);
    if (html === drawn && !force) return;
    drawn = html;
    const focused = document.activeElement instanceof HTMLElement && body.contains(document.activeElement) ? focusKey(document.activeElement) : null;
    body.innerHTML = html;
    if (focused) body.querySelector<HTMLElement>(focused)?.focus();
  };

  // ---- Loading ----

  const loadMail = async (): Promise<MailAccounts | null> => {
    try {
      accounts = await loadMailAccounts();
      if (!closed && section === mail) say("");
    } catch (e) {
      // Elsewhere it is only a line in the list, and Sync says why.
      accounts = null;
      if (!closed && section === mail) say(`Could not load the accounts: ${errorText(e)}`);
    }
    draw();
    return accounts;
  };

  const load = async (): Promise<void> => {
    try {
      settings = await unwrap(api.readSettings());
      modelsPart?.draw();
      draw();
    } catch (e) {
      if (!closed && section) say(`Could not read the settings: ${errorText(e)}`);
    }
  };

  /** The models, for the line in the list; the section loads its own. */
  const loadAi = async (): Promise<void> => {
    try {
      ai = await aiApi.models();
    } catch {
      ai = null;
    }
    draw();
  };

  const loadBackups = async (): Promise<void> => {
    try {
      backups = await loadBackupsInfo();
    } catch {
      backups = null;
    }
    draw();
  };

  const check = async (): Promise<void> => {
    try {
      const info = await api.syncInfo();
      syncAtom.set({ ...syncAtom.get(), info });
      if (!closed) say("");
    } catch (e) {
      if (!closed) say(`Could not check the server: ${errorText(e)}`);
    }
  };

  // ---- Buttons ----

  const signingIn = signIn(loadMail, () => accounts, (waiting) => {
    ui.waiting = waiting;
    draw();
  });

  const copyText = (name: string): string => {
    const { info } = syncAtom.get();
    if (name.startsWith("option:")) return `services.maia.${name.slice("option:".length)}`;
    if (!info) return "";
    return { address: serverUrl(info), key: info.apiKey, payload: pairingPayload(info) }[name] ?? "";
  };

  const disconnect = async (account: string): Promise<void> => {
    const a = accounts?.accounts.find((x) => x.id === account);
    if (!a) return say("The server does not answer, so the account cannot be disconnected now.");
    if (!(await confirmDialog(`Disconnect ${a.address}?`, "Its mail and calendar events leave maia. Nothing is deleted from the account itself.", "Disconnect"))) return;
    await unwrap(api.disconnectMailAccount(account));
    await loadMail();
  };

  const act = async (target: HTMLButtonElement): Promise<void> => {
    const { action, copy, provider, account } = target.dataset;
    if (action === "show-key") {
      ui.keyShown = !ui.keyShown;
      draw();
    } else if (action === "copy") {
      const label = target.textContent;
      if (label === "Copied") return;
      await navigator.clipboard.writeText(copyText(copy!));
      target.textContent = "Copied";
      window.setTimeout(() => (target.textContent = label), 2000);
    } else if (action === "check") {
      target.disabled = true;
      await check();
      target.disabled = false;
    } else if (action === "connect") await signingIn.start(provider as "google" | "microsoft");
    else if (action === "disconnect") await disconnect(account!);
  };

  body.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action]");
    if (!target || !section) return;
    act(target).catch((e) => {
      if (!closed) say(errorText(e));
    });
  });
  body.addEventListener("submit", (event) => {
    const form = event.target as HTMLFormElement;
    if (!form.matches("[data-backup-keep]")) return;
    event.preventDefault();
    const count = Number.parseInt(new FormData(form).get("count") as string, 10);
    if (!(count >= 1 && count <= 365)) return say("Keep 1 to 365 backups");
    setBackupsKept(count)
      .then(async ({ removed }) => {
        toast(`Keeping ${count} backups${removed ? `; ${removed} older deleted` : ""}`, "ok");
        say("");
        await loadBackups();
      })
      .catch((e) => {
        if (!closed) say(`Could not save: ${errorText(e)}`);
      });
  });
  slot("list").addEventListener("click", () => {
    fromList = true;
    // Forgotten when a question keeps this section open.
    window.setTimeout(() => (fromList = false), 200);
  });

  // ---- Opening ----

  if (!known) body.innerHTML = emptyList("There is no such section", "Choose one from the list.");
  const unmountAppearance = id === "appearance" ? mountAppearance(body) : null;
  const modelsPart =
    section === models
      ? mountModels(body, {
          say,
          changed: (models, status) => {
            ai = models;
            health = status;
            drawList();
          },
        })
      : null;
  draw();
  void load();
  void loadMail();
  if (section !== models) void loadAi();
  // Back from the browser, whatever happened there.
  const onFocus = (): void => void (section === mail && loadMail());
  window.addEventListener("focus", onFocus);
  const timer = section === sync ? window.setInterval(() => void check(), CHECK_MS) : 0;
  if (section === sync) {
    void check();
    void loadBackups();
  }
  const unsubs = [syncAtom.listen(() => draw()), appearanceAtom.listen(() => draw())];
  return () => {
    closed = true;
    signingIn.stop();
    window.clearInterval(timer);
    window.removeEventListener("focus", onFocus);
    unmountAppearance?.();
    modelsPart?.close();
    unsubs.forEach((unsub) => unsub());
  };
}

/** Finds the same button again after a redraw. */
function focusKey(e: HTMLElement): string | null {
  const parts = ["action", "copy", "model", "provider", "account"].filter((k) => e.dataset[k]).map((k) => `[data-${k}='${CSS.escape(e.dataset[k]!)}']`);
  return parts.length ? parts.join("") : null;
}
