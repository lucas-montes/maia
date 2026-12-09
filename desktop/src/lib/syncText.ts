import type { MailAccount, MailProvider, SyncInfo } from "./api";
import { addDaysMs, startOfDayMs } from "./recurrence";

export const MAIL_NAMES: Record<MailProvider, string> = { google: "Google", microsoft: "Outlook" };

/** "Today at 14:05", "Yesterday at 14:05", "3 Dec at 14:05". */
export function when(ms: number, now = Date.now()): string {
  const date = new Date(ms);
  const time = date.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const today = startOfDayMs(now);
  if (ms >= today) return `Today at ${time}`;
  if (ms >= addDaysMs(today, -1)) return `Yesterday at ${time}`;
  const year = date.getFullYear() === new Date(now).getFullYear() ? undefined : "numeric";
  return `${date.toLocaleDateString(undefined, { day: "numeric", month: "short", year })} at ${time}`;
}

/** Something maia syncs with, and how that is going. */
export interface Source {
  name: string;
  words: string;
  /** Null when there is nothing to point out. */
  state: "waiting" | "failed" | null;
  /** The section of Settings it is set in. */
  section: "sync" | "money" | "mail";
}

function mailSource(a: MailAccount, all: MailAccount[], now: number): Source {
  const twice = all.filter((b) => b.provider === a.provider).length > 1;
  const source = (words: string, state: Source["state"] = null): Source => ({ name: twice ? a.address : MAIL_NAMES[a.provider], words, state, section: "mail" });
  if (a.status === "reconnect") return source("Signed out", "waiting");
  if (a.lastError) return source("Last sync failed", "failed");
  return source(a.lastSyncAt ? when(a.lastSyncAt, now) : "Connected");
}

export function sources({ times, trading212On }: SyncInfo, now = Date.now()): Source[] {
  if (!times) return [];
  const { phone, trading212, mail } = times;
  const list: Source[] = [{ name: "Phone", words: phone ? when(phone, now) : "Not synced yet", state: null, section: "sync" }];
  if (trading212On) {
    const failed = trading212.error !== null;
    list.push({ name: "Trading 212", words: failed ? "Last sync failed" : trading212.lastAt ? when(trading212.lastAt, now) : "Not synced yet", state: failed ? "failed" : null, section: "money" });
  }
  return [...list, ...mail.map((a) => mailSource(a, mail, now))];
}
