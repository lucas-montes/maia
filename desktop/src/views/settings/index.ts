import { formatAddress } from "../../lib/address";
import { api, type MailAccounts, type SecretsPatch, type SettingsData } from "../../lib/api";
import { appearanceAtom, chosenPalette } from "../../lib/appearance";
import { el, escapeHtml } from "../../lib/dom";
import { guardForm, mayLeave } from "../../lib/leave";
import { confirmDialog } from "../../lib/overlay";
import { pairingCode, pairingPayload, pairingProblem, serverUrl } from "../../lib/pairing";
import { syncAtom } from "../../lib/stores";
import { button, emptyList, errorText, notice, problem, type State } from "../../ui/parts";
import { mountAppearance } from "./appearance";
import { loadMailAccounts, signIn, unwrap } from "./mailAccounts";
import type { Data, Section, Status, Ui } from "./rows";
import { mail, models, money, storage, sync } from "./sections";

const RESTART = "sudo systemctl restart maia";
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
/** A secret was saved, which the running server has not read yet. */
let restartNeeded = false;
/** A section was chosen in the list, which is drawn anew: keep the focus there. */
let fromList = false;

function appearanceStatus(): Status {
  const { appearance } = appearanceAtom.get();
  const dark = chosenPalette(appearance, "dark").name;
  const light = chosenPalette(appearance, "light").name;
  return { words: { system: `${dark} or ${light}, like the system`, dark: `Dark: ${dark}`, light: `Light: ${light}` }[appearance.mode] };
}

function randomKey(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(24)), (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Settings: the sections on the left, the open one beside them.
 *
 * Everything that is not a secret is set under `services.maia` in the host's
 * NixOS configuration and only shown here, as running. Saved from here are the
 * secrets (to the per-user overlay) and the colors (to a file of their own).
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

  const ui: Ui = { editing: null, keyShown: false, results: {}, waiting: null, code: "" };
  let closed = false;
  let drawn = "";
  let listed = "";
  let release: (() => void) | null = null;

  const data = (): Data | null => settings && { settings, sync: syncAtom.get().info, mail: accounts };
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

  /** Redraws what changed. An open field is left alone, unless `force`. */
  const draw = (force = false): void => {
    if (closed) return;
    drawList();
    const d = data();
    if (!section || !d || (ui.editing && !force)) return;
    if (section === sync && d.sync && !pairingProblem(d.sync)) ui.code = pairingCode(d.sync, draw);
    const restart = restartNeeded
      ? notice(`<span>Saved. It takes effect after <code>${RESTART}</code> and reopening this app.</span>${button({ label: "Copy the command", action: "copy", data: { copy: "restart" } })}`)
      : "";
    const html = restart + section.html(d, ui);
    if (html === drawn && !force) return;
    drawn = html;
    const focused = document.activeElement instanceof HTMLElement && body.contains(document.activeElement) ? focusKey(document.activeElement) : null;
    body.innerHTML = html;
    if (focused) body.querySelector<HTMLElement>(focused)?.focus();
  };

  // ---- Secrets ----

  const close = (): void => {
    const was = ui.editing;
    release?.();
    release = null;
    ui.editing = null;
    draw(true);
    if (was) body.querySelector<HTMLElement>(`[data-action='edit'][data-secret='${CSS.escape(was)}']`)?.focus();
  };
  const field = (): HTMLInputElement | null => body.querySelector<HTMLInputElement>("form [name='secret']");

  const edit = async (secret: string): Promise<void> => {
    if (!(await mayLeave()) || closed) return;
    release?.();
    ui.editing = secret;
    draw(true);
    field()?.focus();
    release = guardForm(() => Boolean(field()?.value.trim()));
  };

  const saveSecrets = async (patch: SecretsPatch, live = false): Promise<void> => {
    const res = await api.saveSecrets(patch);
    if (!res.success) throw new Error(res.error ?? "the file could not be written");
    if (!live) restartNeeded = true;
  };

  const save = async (form: HTMLFormElement): Promise<void> => {
    const d = data();
    const secret = d && section?.secrets?.(d).find((s) => s.id === ui.editing);
    const submit = form.querySelector<HTMLButtonElement>("[type='submit']")!;
    const input = field()!;
    if (!secret || submit.disabled) return;
    const text = input.value.trim();
    const wrong = text ? secret.check?.(text) : "Fill this in, or cancel";
    const fail = (words: string): void => {
      form.querySelector(".ui-error")!.textContent = words;
      input.toggleAttribute("aria-invalid", Boolean(words));
    };
    fail(wrong ?? "");
    if (wrong) return;
    submit.disabled = true;
    try {
      await saveSecrets(secret.patch(text), secret.live);
    } catch (e) {
      submit.disabled = false;
      return fail(`Not saved: ${errorText(e)}`);
    }
    if (secret.model) delete ui.results[secret.model];
    // With a new ID its service can be connected, which the server tells.
    await Promise.all([load(), ...(section === mail ? [loadMail()] : [])]);
    if (!closed) close();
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
      draw();
    } catch (e) {
      if (!closed && section) say(`Could not read the settings: ${errorText(e)}`);
    }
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
    if (name === "restart") return RESTART;
    if (name.startsWith("option:")) return `services.maia.${name.slice("option:".length)}`;
    if (!info) return "";
    return { address: serverUrl(info), key: info.apiKey, payload: pairingPayload(info) }[name] ?? "";
  };

  /** Sends one tiny request to a model, with a key typed but not saved yet if
   *  there is one, and says in its row how it went. */
  const test = async (model: string, target: HTMLButtonElement): Promise<void> => {
    const m = settings?.effective.models?.[model];
    if (!m) return;
    const tell = (state: State, words: string): void => {
      ui.results[model] = [state, words];
      const result = body.querySelector<HTMLElement>(`[data-result='${CSS.escape(model)}']`);
      if (!result) return;
      result.className = `ui-state-${state}`;
      result.textContent = words;
    };
    const typed = ui.editing === `model:${model}` ? field()?.value.trim() : "";
    target.disabled = true;
    tell("busy", "Testing");
    try {
      const { ok, latencyMs, error } = await unwrap(api.testModel({ id: model, provider: m.provider, baseUrl: m.baseUrl, model: m.model, apiKey: typed || undefined }));
      if (ok) tell("done", `Answered in ${latencyMs} ms`);
      else tell("failed", error ?? "No usable answer");
    } catch (e) {
      tell("failed", errorText(e));
    } finally {
      target.disabled = false;
    }
  };

  const disconnect = async (account: string): Promise<void> => {
    const a = accounts?.accounts.find((x) => x.id === account);
    if (!a) return say("The server does not answer, so the account cannot be disconnected now.");
    if (!(await confirmDialog(`Disconnect ${a.address}?`, "Its mail and calendar events leave maia. Nothing is deleted from the account itself.", "Disconnect"))) return;
    await unwrap(api.disconnectMailAccount(account));
    await loadMail();
  };

  const clearTrading212 = async (): Promise<void> => {
    if (!(await confirmDialog("Clear the credentials?", "The account is not read again until you save new ones. What was imported stays.", "Clear"))) return;
    await saveSecrets({ trading212Key: null, trading212Secret: null });
    await load();
  };

  const act = async (target: HTMLButtonElement): Promise<void> => {
    const { action, secret, copy, model, provider, account } = target.dataset;
    if (action === "edit") await edit(secret!);
    else if (action === "cancel") close();
    else if (action === "show-key") {
      ui.keyShown = !ui.keyShown;
      draw();
    } else if (action === "generate") {
      const input = field()!;
      input.value = randomKey();
      // Shown, so it can be copied to the phone.
      input.type = "text";
      input.select();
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
    } else if (action === "test") await test(model!, target);
    else if (action === "connect") await signingIn.start(provider as "google" | "microsoft");
    else if (action === "disconnect") await disconnect(account!);
    else if (action === "clear-trading212") await clearTrading212();
  };

  body.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action]");
    if (!target || !section) return;
    act(target).catch((e) => {
      if (!closed) say(errorText(e));
    });
  });
  body.addEventListener("submit", (event) => {
    event.preventDefault();
    void save(event.target as HTMLFormElement);
  });
  body.addEventListener("keydown", async (event) => {
    if (event.key !== "Escape" || !ui.editing) return;
    event.preventDefault();
    if (await mayLeave()) close();
  });
  slot("list").addEventListener("click", () => {
    fromList = true;
    // Forgotten when a question keeps this section open.
    window.setTimeout(() => (fromList = false), 200);
  });

  // ---- Opening ----

  if (!known) body.innerHTML = emptyList("There is no such section", "Choose one from the list.");
  const unmountAppearance = id === "appearance" ? mountAppearance(body) : null;
  draw();
  void load();
  void loadMail();
  // Back from the browser, whatever happened there.
  const onFocus = (): void => void (section === mail && loadMail());
  window.addEventListener("focus", onFocus);
  const timer = section === sync ? window.setInterval(() => void check(), CHECK_MS) : 0;
  if (section === sync) void check();
  const unsubs = [syncAtom.listen(() => draw()), appearanceAtom.listen(() => draw())];
  return () => {
    closed = true;
    release?.();
    signingIn.stop();
    window.clearInterval(timer);
    window.removeEventListener("focus", onFocus);
    unmountAppearance?.();
    unsubs.forEach((unsub) => unsub());
  };
}

/** Finds the same button again after a redraw. */
function focusKey(e: HTMLElement): string | null {
  const parts = ["action", "secret", "copy", "model", "provider", "account"].filter((k) => e.dataset[k]).map((k) => `[data-${k}='${CSS.escape(e.dataset[k]!)}']`);
  return parts.length ? parts.join("") : null;
}
