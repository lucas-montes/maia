import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type Envelope, type MailAccount, type MailAccounts, type MailProvider } from "../../lib/api";
import { MAIL_NAMES, when } from "../../lib/syncText";
import { button, notice, type ButtonSpec, type State } from "../../ui/parts";
import { row, secretRow, strip, type Data, type Secret, type Section } from "./rows";

/** How often to look while a sign-in is under way, and for how long: the server
 *  gives it 10 minutes. */
const LOOK_EVERY = 2000;
const LOOK_FOR = 10 * 60_000;

export async function unwrap<T>(call: Promise<Envelope<T>>): Promise<T> {
  const res = await call;
  if (!res.success || res.data == null) throw new Error(res.error ?? "the server gave no reason");
  return res.data;
}

export const loadMailAccounts = (): Promise<MailAccounts> => unwrap(api.listMailAccounts());

/** The line about the accounts in the list of sections. */
export function mailSummary(accounts: MailAccount[]): string {
  const lost = accounts.filter((a) => a.status === "reconnect").length;
  if (lost) return lost === 1 ? "1 account has to be connected again" : `${lost} accounts have to be connected again`;
  return accounts.map((a) => a.address).join(", ") || "None connected";
}

/** Both IDs sit beside others that look right, so a wrong one is worth catching. */
export function checkClientId(provider: MailProvider, text: string): string | null {
  if (provider === "google") return /^[\w-]+\.apps\.googleusercontent\.com$/.test(text) ? null : "It ends in .apps.googleusercontent.com";
  return /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(text) ? null : "It looks like 1a2b3c4d-0000-0000-0000-000000000000";
}

/** As the server says, or as last saved while it does not answer. */
const accountsOf = (d: Data): MailAccount[] | null => d.mail?.accounts ?? d.sync?.times?.mail ?? null;

function accountRow(a: MailAccount): string {
  const disconnect: ButtonSpec = { label: "Disconnect", action: "disconnect", data: { account: a.id } };
  const [hint, state]: [string, State | undefined] =
    a.status === "reconnect"
      ? ["Signed out, so nothing new arrives", "waiting"]
      : a.lastError
        ? [`Last sync failed: ${a.lastError}`, "failed"]
        : [a.lastSyncAt ? `Synced: ${when(a.lastSyncAt)}` : "Connected", undefined];
  const reconnect: ButtonSpec[] = a.status === "reconnect" ? [{ label: "Reconnect", kind: "main", action: "connect", data: { provider: a.provider } }] : [];
  return row({ label: MAIL_NAMES[a.provider], value: a.address, state, hint, buttons: [disconnect, ...reconnect] });
}

const registration = ({ settings: { secrets } }: Data): Secret[] => [
  { id: "googleClientId", label: "Google client ID", isSet: secrets.googleClientId, plain: true, live: true, check: (t) => checkClientId("google", t), patch: (googleClientId) => ({ googleClientId }) },
  { id: "googleClientSecret", label: "Google client secret", isSet: secrets.googleClientSecret, live: true, patch: (googleClientSecret) => ({ googleClientSecret }) },
  { id: "microsoftClientId", label: "Microsoft client ID", isSet: secrets.microsoftClientId, plain: true, live: true, check: (t) => checkClientId("microsoft", t), patch: (microsoftClientId) => ({ microsoftClientId }) },
];

/** Settings › Mail accounts. */
export const mail: Section = {
  title: "Mail accounts",
  lead: "The Google and Outlook accounts maia reads",
  status: (d) => {
    const accounts = accountsOf(d);
    if (!accounts) return { words: "" };
    return { words: mailSummary(accounts), state: accounts.some((a) => a.status === "reconnect") ? "waiting" : undefined };
  },
  secrets: registration,
  html: (d, ui) => {
    const ready = d.mail?.ready ?? { google: false, microsoft: false };
    const connect = (p: MailProvider): string => button({ label: `Connect ${MAIL_NAMES[p]}`, action: "connect", disabled: !ready[p], data: { provider: p } });
    const missing = d.mail && !(ready.google && ready.microsoft);
    return (
      (ui.waiting ? notice(`Finish signing in to ${MAIL_NAMES[ui.waiting]} in your browser. This page updates by itself.`) : "") +
      strip(
        "Accounts",
        "Disconnecting deletes nothing from the account itself.",
        `${(accountsOf(d) ?? []).map(accountRow).join("")}<div class="ui-actions set-more">${connect("google")}${connect("microsoft")}</div>${missing ? "<small>A service can be connected once its client ID is saved below.</small>" : ""}`,
      ) +
      strip(
        "maia's registration",
        "What lets maia ask for a sign-in; docs/connect-mail-accounts.md says where to get it. Changing an ID signs its accounts out.",
        registration(d).map((s) => secretRow(s, ui)).join(""),
      )
    );
  },
};

interface SignIn {
  start: (provider: MailProvider) => Promise<void>;
  stop: () => void;
}

/** Opens a sign-in in the browser, and calls `look` until an account more
 *  works, or the time the server gives it is over. */
export function signIn(look: () => Promise<MailAccounts | null>, working: () => MailAccounts | null, changed: (waiting: MailProvider | null) => void): SignIn {
  let timer = 0;
  let turn = 0;
  const count = (m: MailAccounts | null): number => m?.accounts.filter((a) => a.status === "connected").length ?? 0;
  const stop = (): void => {
    turn++;
    window.clearInterval(timer);
  };
  return {
    stop,
    start: async (provider) => {
      stop();
      changed(null);
      const mine = turn;
      const before = count(working());
      const { url } = await unwrap(api.connectMailAccount(provider));
      if (mine !== turn) return;
      await openUrl(url);
      if (mine !== turn) return;
      changed(provider);
      const until = Date.now() + LOOK_FOR;
      timer = window.setInterval(async () => {
        const now = Date.now() < until ? await look() : null;
        if (mine !== turn || (now ? count(now) <= before : Date.now() < until)) return;
        stop();
        changed(null);
      }, LOOK_EVERY);
    },
  };
}
