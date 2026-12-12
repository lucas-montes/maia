import { invoke } from "@tauri-apps/api/core";
import type { Envelope } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { toast } from "../lib/overlay";
import { when } from "../lib/syncText";
import { mountItemPage } from "../ui/itemPage";
import { mountListPage } from "../ui/listPage";
import { button, stateLabel } from "../ui/parts";

/** One backup the phone sent and the server keeps (`maia_read::backups`). */
export interface Backup {
  id: string;
  receivedAt: number;
  file: string;
  bytes: number;
  /** Rows per table; null when it could not be read. */
  tables: Record<string, number> | null;
  rows: number | null;
  /** How many of the phone's preferences it carries. */
  settings: number | null;
  error: string | null;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const res = await invoke<Envelope<T>>(command, args);
  if (!res.success) throw new Error(res.error ?? "no answer");
  return res.data as T;
}

/** The phone's groups and their tables, in the phone's order
 *  (`_ownership` in mobile/lib/src/sync/local_backup.dart). */
export const PHONE_GROUPS: [group: string, tables: string[]][] = [
  ["Tasks", ["tasks", "task_tags", "task_goals", "task_notes"]],
  ["Notes", ["notes", "note_tags", "note_workouts", "note_audio"]],
  ["Goals", ["goals", "goal_tags", "goal_progress_entries", "goal_workouts", "goal_notes"]],
  ["Workouts", ["workouts", "workout_exercises", "exercise_sets", "workout_templates", "workout_template_exercises", "workout_template_sets"]],
  ["Meals", ["meals", "meal_foods"]],
  ["Body", ["body_metrics"]],
  ["Budget", ["accounts", "fx_rates", "transactions"]],
  ["Receipts", ["receipts"]],
  ["Tags", ["tags"]],
  ["Exercises", ["exercises"]],
  ["Foods", ["foods", "food_ingredients"]],
  ["Ingredients", ["stores", "ingredients", "ingredient_prices", "ingredient_pictures"]],
];

export interface GroupRows {
  group: string;
  rows: number;
  tables: [table: string, rows: number][];
}

/** A backup's tables under the phone's groups; tables the phone no longer
 *  names (or names after this list was written) go under "Other". Groups the
 *  backup does not carry are left out. */
export function byGroup(tables: Record<string, number>): GroupRows[] {
  const left = new Map(Object.entries(tables));
  const out: GroupRows[] = [];
  const add = (group: string, names: string[]) => {
    const found = names.filter((t) => left.has(t)).map((t): [string, number] => [t, left.get(t)!]);
    for (const [t] of found) left.delete(t);
    if (found.length) out.push({ group, rows: found.reduce((sum, [, n]) => sum + n, 0), tables: found });
  };
  for (const [group, names] of PHONE_GROUPS) add(group, names);
  add("Other", [...left.keys()].sort());
  return out;
}

/** "113 KB", "1.4 MB". */
export function sizeText(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

const tableName = (t: string): string => t.replace(/_/g, " ");

const count = (n: number | null): string => (n === null ? "–" : n.toLocaleString());

function details(b: Backup): string {
  const facts = `<div class="backup-facts">
    <div><small>Received</small><b>${escapeHtml(when(b.receivedAt))}</b></div>
    <div><small>Size</small><b>${escapeHtml(sizeText(b.bytes))}</b></div>
    <div><small>Rows</small><b>${escapeHtml(count(b.rows))}</b></div>
    <div><small>Settings</small><b>${b.settings === null ? "Not in it" : escapeHtml(`${b.settings} preferences`)}</b></div>
  </div>`;
  const file = `<p class="backup-file"><span class="ui-note">${escapeHtml(b.file)}</span>${button({ label: "Show in folder", action: "reveal" })}</p>`;
  if (b.error || !b.tables) {
    return `<div class="backup-page">${facts}<p>${stateLabel("failed", "Could not be read")} <span class="ui-note">${escapeHtml(b.error ?? "")}</span></p><p class="ui-note">It is kept as it came: the phone may still restore it.</p>${file}</div>`;
  }
  const rows = byGroup(b.tables)
    .map(
      (g) =>
        `<tr class="backup-group"><td>${escapeHtml(g.group)}</td><td class="ui-number">${g.rows.toLocaleString()}</td></tr>` +
        g.tables.map(([t, n]) => `<tr><td class="ui-note backup-table">${escapeHtml(tableName(t))}</td><td class="ui-number ui-note">${n.toLocaleString()}</td></tr>`).join(""),
    )
    .join("");
  return `<div class="backup-page">${facts}<table class="ui-table backup-tables"><thead><tr><th scope="col">What it holds</th><th scope="col" class="ui-number">Rows</th></tr></thead><tbody>${rows}</tbody></table>${file}</div>`;
}

function mountBackup(root: HTMLElement, id: string): () => void {
  return mountItemPage<Backup>(root, id, {
    view: "backups",
    list: "Backups",
    noun: "backup",
    load: async (backup) => {
      const res = await invoke<Envelope<Backup>>("get_backup", { id: backup });
      if (!res.success) {
        if (res.error?.endsWith("not found")) return null;
        throw new Error(res.error ?? "no answer");
      }
      return res.data ?? null;
    },
    title: (b) => `Backup of ${new Date(b.receivedAt).toLocaleString(undefined, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" })}`,
    details,
    onDetails: (element, b) => {
      const click = (e: Event) => {
        if (!(e.target as HTMLElement).closest("[data-action=reveal]")) return;
        call<null>("reveal_backup", { id: b.id }).catch((err: unknown) => toast(err instanceof Error ? err.message : String(err), "err"));
      };
      element.addEventListener("click", click);
      return () => element.removeEventListener("click", click);
    },
    note: "Sent from the phone",
    form: null,
  });
}

/** The phone's backups the server keeps, newest first. */
export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountBackup(root, item);
  let keep = 30;
  return mountListPage<Backup>(root, {
    view: "backups",
    title: "Backups",
    noun: ["backup", "backups"],
    id: (b) => b.id,
    load: async () => {
      const res = await call<{ backups: Backup[]; keep: number }>("list_backups");
      keep = res.keep;
      return res.backups;
    },
    countNote: () => `the newest ${keep} are kept (Settings › Sync)`,
    text: (b) => when(b.receivedAt),
    search: false,
    columns: [
      { title: "Received", sort: (b) => b.receivedAt, cell: (b) => escapeHtml(when(b.receivedAt)) },
      { title: "Rows", sort: (b) => b.rows, cell: (b) => (b.error ? stateLabel("failed", "Could not be read") : escapeHtml(count(b.rows))), number: true },
      { title: "Settings", sort: (b) => b.settings, cell: (b) => `<span class="ui-note">${b.settings === null ? "–" : escapeHtml(String(b.settings))}</span>`, number: true, hide: "narrow" },
      { title: "Size", sort: (b) => b.bytes, cell: (b) => `<span class="ui-note">${escapeHtml(sizeText(b.bytes))}</span>`, number: true },
    ],
    empty: { title: "No backups yet", how: "On the phone, open Sync › Backups and tap Back up to server." },
    create: null,
    note: "Sent from the phone",
  });
}

/** What Settings › Sync says about the backups. */
export interface BackupsInfo {
  keep: number;
  count: number;
  newest: number | null;
}

export async function loadBackupsInfo(): Promise<BackupsInfo> {
  const { backups, keep } = await call<{ backups: Backup[]; keep: number }>("list_backups");
  return { keep, count: backups.length, newest: backups[0]?.receivedAt ?? null };
}

/** `PUT /backup/keep`: older backups are deleted at once. */
export async function setBackupsKept(count: number): Promise<{ count: number; removed: number }> {
  return call("matching_request", { method: "PUT", path: "/backup/keep", body: { count } });
}
