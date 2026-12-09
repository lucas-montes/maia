import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type Envelope, type MailAccount, type MailAccounts, type MailProvider, type SecretFlags, type SecretsPatch } from "../../lib/api";
import { escapeHtml, formatEpoch } from "../../lib/dom";
import { confirmDialog } from "../../lib/overlay";
import type { Field } from "../../ui/form";
import { mountItemPage } from "../../ui/itemPage";
import { button, errorText, notice, problem, section, stateLabel } from "../../ui/parts";

/** What the page shows. `mail` is null when the server did not answer. */
interface Data {
  secrets: SecretFlags;
  mail: MailAccounts | null;
  failure: string;
}

const NAMES: Record<MailProvider, string> = { google: "Google", microsoft: "Outlook" };

/** How often to look while a sign-in is under way, and for how long: the server
 *  gives it 10 minutes. */
const LOOK_EVERY = 2000;
const LOOK_FOR = 10 * 60_000;

async function unwrap<T>(call: Promise<Envelope<T>>): Promise<T> {
  const res = await call;
  if (!res.success || res.data == null) throw new Error(res.error ?? "the server gave no reason");
  return res.data;
}

export async function loadMailAccounts(): Promise<MailAccounts> {
  return unwrap(api.listMailAccounts());
}

/** The settings list's line about the accounts. */
export function mailSummary(mail: MailAccounts | null): string {
  if (!mail) return "";
  const lost = mail.accounts.filter((a) => a.status === "reconnect").length;
  if (lost) return lost === 1 ? "1 account has to be connected again" : `${lost} accounts have to be connected again`;
  return mail.accounts.map((a) => a.address).join(", ") || "None connected";
}

function accountState(a: MailAccount): string {
  if (a.status === "reconnect") return stateLabel("failed", "Connect again");
  if (a.lastError) return `${stateLabel("failed", "Last sync failed")}<small>${escapeHtml(a.lastError)}</small>`;
  return stateLabel("done", "Connected") + (a.lastSyncAt ? `<small>Synced ${escapeHtml(formatEpoch(a.lastSyncAt))}</small>` : "");
}

function accountSection(a: MailAccount): string {
  const reconnect = a.status === "reconnect" ? button({ label: "Reconnect", action: "connect", data: { provider: a.provider } }) : "";
  return section(
    a.address,
    `<dl class="ui-facts"><dt>Service</dt><dd>${NAMES[a.provider]}</dd><dt>State</dt><dd>${accountState(a)}</dd></dl>`,
    `<div class="ui-actions">${reconnect}${button({ label: "Disconnect", kind: "danger", action: "disconnect", data: { account: a.id } })}</div>`,
  );
}

function details({ secrets, mail, failure }: Data, waiting: MailProvider | null): string {
  const ready = mail?.ready ?? { google: false, microsoft: false };
  const connect = (p: MailProvider): string => button({ label: `Connect ${NAMES[p]}`, action: "connect", disabled: !ready[p], data: { provider: p } });
  const missing = mail && !(ready.google && ready.microsoft);
  const flag = (label: string, isSet: boolean): string => `<dt>${label}</dt><dd>${isSet ? stateLabel("done", "Set") : stateLabel("busy", "Not set")}</dd>`;
  return [
    problem(failure),
    waiting ? notice(`Finish signing in to ${NAMES[waiting]} in your browser. This page updates by itself.`) : "",
    ...(mail?.accounts ?? []).map(accountSection),
    section(
      "Add an account",
      `<div class="ui-actions">${connect("google")}${connect("microsoft")}</div>${missing ? `<span class="ui-note">Each service needs maia's client ID first. Press Edit to enter it; docs/connect-mail-accounts.md says where to get one.</span>` : ""}`,
    ),
    section(
      "maia's registration",
      `<dl class="ui-facts">${flag("Google client ID", secrets.googleClientId)}${flag("Google client secret", secrets.googleClientSecret)}${flag("Microsoft client ID", secrets.microsoftClientId)}</dl>`,
    ),
  ].join("");
}

/** Both IDs sit beside others that look right, so a wrong one is worth catching. */
export function checkClientId(provider: MailProvider, text: string): string | null {
  if (provider === "google") return /^[\w-]+\.apps\.googleusercontent\.com$/.test(text) ? null : "It ends in .apps.googleusercontent.com";
  return /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(text) ? null : "It looks like 1a2b3c4d-0000-0000-0000-000000000000";
}

function fields({ secrets }: Data): Field[] {
  const keep = (isSet: boolean): string => (isSet ? "Leave empty to keep it" : "Not set");
  return [
    { name: "googleClientId", label: "Google client ID", placeholder: keep(secrets.googleClientId), check: (t) => checkClientId("google", t) },
    { name: "googleClientSecret", label: "Google client secret", type: "password", placeholder: keep(secrets.googleClientSecret) },
    { name: "microsoftClientId", label: "Microsoft client ID", placeholder: keep(secrets.microsoftClientId), check: (t) => checkClientId("microsoft", t), hint: "The Application (client) ID. Changing an ID signs its accounts out." },
  ];
}

/** Settings › Mail accounts. */
export function mountMailAccounts(root: HTMLElement): () => void {
  let waiting: MailProvider | null = null;

  const load = async (): Promise<Data> => {
    const settings = await unwrap(api.readSettings());
    try {
      return { secrets: settings.secrets, mail: await loadMailAccounts(), failure: "" };
    } catch (e) {
      return { secrets: settings.secrets, mail: null, failure: `Could not load the accounts: ${errorText(e)}` };
    }
  };

  /** Runs the buttons of the details on screen, and redraws them. */
  const run = (element: HTMLElement, first: Data): (() => void) => {
    let data = first;
    let timer = 0;
    let closed = false;
    const draw = (): void => {
      if (!closed) element.innerHTML = details(data, waiting);
    };
    const stopWaiting = (): void => {
      window.clearInterval(timer);
      waiting = null;
    };
    const fail = (what: string, e: unknown): void => {
      data = { ...data, failure: `${what}: ${errorText(e)}` };
      draw();
    };
    const look = async (): Promise<void> => {
      const working = (d: Data): number => d.mail?.accounts.filter((a) => a.status === "connected").length ?? 0;
      try {
        const mail = await loadMailAccounts();
        if (closed) return;
        const next = { ...data, mail, failure: "" };
        if (working(next) > working(data)) stopWaiting();
        // Left alone while nothing changed, so a button keeps its focus.
        const changed = JSON.stringify(next) !== JSON.stringify(data);
        data = next;
        if (changed) draw();
      } catch (e) {
        if (!closed) fail("Could not load the accounts", e);
      }
    };

    const connect = async (provider: MailProvider): Promise<void> => {
      stopWaiting();
      try {
        const { url } = await unwrap(api.connectMailAccount(provider));
        if (closed) return;
        await openUrl(url);
        if (closed) return;
        waiting = provider;
        data = { ...data, failure: "" };
        const until = Date.now() + LOOK_FOR;
        timer = window.setInterval(() => {
          if (Date.now() < until) return void look();
          stopWaiting();
          draw();
        }, LOOK_EVERY);
        draw();
      } catch (e) {
        if (!closed) fail(`Could not connect to ${NAMES[provider]}`, e);
      }
    };

    const disconnect = async (id: string): Promise<void> => {
      const account = data.mail?.accounts.find((a) => a.id === id);
      const consequence = "Its mail and calendar events leave maia. Nothing is deleted from the account itself.";
      if (!account || !(await confirmDialog(`Disconnect ${account.address}?`, consequence, "Disconnect"))) return;
      try {
        await unwrap(api.disconnectMailAccount(id));
        await look();
      } catch (e) {
        if (!closed) fail(`Could not disconnect ${account.address}`, e);
      }
    };

    const onClick = (event: MouseEvent): void => {
      const target = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action]");
      if (target?.dataset.action === "connect") void connect(target.dataset.provider as MailProvider);
      else if (target?.dataset.action === "disconnect") void disconnect(target.dataset.account!);
    };
    // Back from the browser, whatever happened there.
    const onFocus = (): void => void look();
    element.addEventListener("click", onClick);
    window.addEventListener("focus", onFocus);
    return () => {
      closed = true;
      stopWaiting();
      element.removeEventListener("click", onClick);
      window.removeEventListener("focus", onFocus);
    };
  };

  return mountItemPage<Data>(root, "mail", {
    view: "settings",
    list: "Settings",
    noun: "section",
    load,
    title: () => "Mail accounts",
    details: (d) => details(d, waiting),
    onDetails: run,
    form: {
      fields: (d) => fields(d!),
      save: async (values) => {
        const patch = Object.fromEntries(Object.entries(values).filter(([, v]) => v !== null)) as SecretsPatch;
        // The server reads these when it needs them, so no restart is asked for.
        if (Object.keys(patch).length) await unwrap(api.saveSecrets(patch));
        return "mail";
      },
    },
  });
}
