import { formatAddress } from "../lib/address";
import { api, type Goal, type GoalDetail } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { amountText, latestText, progressOf, statusOrder, statusState, statusWords, targetText } from "../lib/goals";
import { dayDate, shortDate } from "../lib/training";
import { datedLine, type DrawnChart } from "../ui/chart";
import { mountItemPage } from "../ui/itemPage";
import { mountListPage } from "../ui/listPage";
import { facts, section, stateLabel } from "../ui/parts";

/* Goals are made, changed and recorded on the phone (server/context/desktop/ui.md);
   here they are only shown. Progress is what was recorded by hand:
   the server does not keep where a self-tracking goal reads from. */

const DAY_MS = 86_400_000;

/** A bar of how far it is, with the share in words beside it. */
function bar(share: number | null): string {
  if (share === null) return `<span class="ui-note">–</span>`;
  const percent = Math.round(share * 100);
  return `<span class="goal-bar" role="img" aria-label="${percent}%"><i style="--share:${percent}%"></i></span><span class="goal-share">${percent}%</span>`;
}

function byText(goal: Pick<Goal, "endDate">): string {
  return goal.endDate === null ? "" : shortDate(goal.endDate);
}

function tasksText(done: number, all: number): string {
  return all ? `${done} of ${all}` : "";
}

// ---- One goal ----

function details(g: GoalDetail): string {
  const latest = g.entries[g.entries.length - 1] ?? null;
  const share = progressOf(g, latest?.value ?? null);
  const top = `<div class="goal-top">${bar(share)}<span>${escapeHtml(g.targetType === "none" ? "No target to measure" : latest ? latestText(g, latest.value) : "Nothing recorded yet")}</span></div>`;
  const chart = g.targetType === "numeric" && g.entries.length > 1 ? `<div class="ui-chart goal-chart"><canvas role="img" aria-label="Every value recorded for ${escapeHtml(g.title)}"></canvas></div>` : "";
  const words = g.description ? `<p class="goal-about">${escapeHtml(g.description)}</p>` : "";
  const hint = latest || g.targetType === "none" ? "" : `<p class="ui-note">Record progress on the phone; it shows here after it syncs.</p>`;
  const progress = section("Progress", top + hint + words + chart);
  const about = facts([
    ["State", statusWords(g.status)],
    ["Target", targetText(g)],
    ["From", dayDate(g.startDate)],
    ["By", g.endDate === null ? "No end date" : dayDate(g.endDate)],
    ["Last recorded", latest ? dayDate(latest.recordedAt) : null],
    ["Reminder", g.reminderEnabled ? `Every day at ${String(Math.floor(g.reminderTimeMinutes / 60)).padStart(2, "0")}:${String(g.reminderTimeMinutes % 60).padStart(2, "0")}` : null],
    ["Tags", g.tags.join(", ")],
  ]);
  const entries = g.entries.length
    ? section(
        "Recorded",
        `<table class="ui-table"><thead><tr><th scope="col">Day</th><th scope="col" class="ui-number">Value</th><th scope="col">Note</th></tr></thead><tbody>${[...g.entries]
          .reverse()
          .map(
            (e) =>
              `<tr><td>${escapeHtml(dayDate(e.recordedAt))}</td><td class="ui-number">${escapeHtml(g.targetType === "boolean" ? (e.value >= 1 ? "Achieved" : "Not yet") : amountText(e.value, g.unit))}</td><td class="ui-note">${escapeHtml(e.note ?? "")}</td></tr>`,
          )
          .join("")}</tbody></table>`,
      )
    : "";
  const link = (view: "calendar" | "notes" | "workouts", id: string, words: string): string =>
    `<a class="ui-link" href="${escapeHtml(formatAddress({ view, item: id }))}">${escapeHtml(words)}</a>`;
  const tasks = g.tasks.length
    ? section(
        "Tasks",
        `<table class="ui-table"><thead><tr><th scope="col">Task</th><th scope="col">Day</th><th scope="col">State</th></tr></thead><tbody>${g.tasks
          .map((t) => {
            const done = t.done === 1 || t.taskStatus === 1;
            const words = t.taskStatus === 2 ? stateLabel("failed", "Cancelled") : done ? stateLabel("done", "Done") : stateLabel("waiting", "To do");
            return `<tr><td>${link("calendar", t.id, t.title)}</td><td class="ui-note">${escapeHtml(dayDate(t.dueDate ?? t.date))}</td><td>${words}</td></tr>`;
          })
          .join("")}</tbody></table>`,
      )
    : "";
  const linked =
    g.notes.length || g.workouts.length
      ? section(
          "Linked to",
          `<dl class="ui-facts">${g.notes.length ? `<dt>Notes</dt><dd>${g.notes.map((n) => link("notes", n.id, n.title || "Untitled")).join(", ")}</dd>` : ""}${
            g.workouts.length ? `<dt>Workouts</dt><dd>${g.workouts.map((w) => link("workouts", w.id, `${w.name ?? "Workout"}, ${shortDate(w.date)}`)).join(", ")}</dd>` : ""
          }</dl>`,
        )
      : "";
  return `${progress}${section("About", about)}${entries}${tasks}${linked}`;
}

function mountChart(element: HTMLElement, g: GoalDetail): (() => void) | void {
  const canvas = element.querySelector<HTMLCanvasElement>(".goal-chart canvas");
  if (!canvas) return;
  const first = g.entries[0].recordedAt;
  const last = g.entries[g.entries.length - 1].recordedAt;
  const chart: DrawnChart = datedLine(canvas, {
    points: g.entries.map((e) => ({ date: e.recordedAt, value: e.value, words: amountText(e.value, g.unit) })),
    from: Math.min(first, g.startDate),
    to: Math.max(last, g.endDate ?? last) + DAY_MS,
    format: (v) => amountText(v, g.unit),
  });
  return () => chart.destroy();
}

function mountGoal(root: HTMLElement, id: string): () => void {
  return mountItemPage<GoalDetail>(root, id, {
    view: "goals",
    list: "Goals",
    noun: "goal",
    load: async (goal) => {
      const res = await api.getGoal(goal);
      if (!res.success) {
        if (res.error?.endsWith("not found")) return null;
        throw new Error(res.error ?? "no answer");
      }
      return res.data ?? null;
    },
    title: (g) => g.title,
    details,
    onDetails: (element, g) => mountChart(element, g),
    form: null,
  });
}

// ---- The list ----

async function load(): Promise<Goal[]> {
  const res = await api.listGoals();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  return res.data.sort((a, b) => statusOrder(a.status) - statusOrder(b.status) || (a.endDate ?? Infinity) - (b.endDate ?? Infinity));
}

export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountGoal(root, item);
  return mountListPage<Goal>(root, {
    view: "goals",
    title: "Goals",
    noun: ["goal", "goals"],
    id: (g) => g.id,
    load,
    text: (g) => [g.title, g.description ?? "", ...g.tags].join(" "),
    filters: [
      {
        name: "status",
        all: "Every state",
        options: (rows) =>
          [...new Set(rows.map((g) => g.status))].sort((a, b) => statusOrder(a) - statusOrder(b)).map((s) => [s, statusWords(s)] as [string, string]),
        match: (g, value) => g.status === value,
      },
    ],
    columns: [
      { title: "Goal", sort: (g) => g.title, cell: (g) => escapeHtml(g.title) },
      { title: "State", sort: (g) => statusOrder(g.status), cell: (g) => stateLabel(statusState(g.status), statusWords(g.status)) },
      { title: "Progress", sort: (g) => progressOf(g, g.latestValue), cell: (g) => `<span class="goal-progress">${bar(progressOf(g, g.latestValue))}</span>` },
      { title: "Latest", sort: (g) => g.latestAt, cell: (g) => `<span class="ui-note">${escapeHtml(latestText(g, g.latestValue))}</span>`, hide: "medium" },
      { title: "Tasks done", sort: (g) => (g.tasks ? g.tasksDone / g.tasks : null), cell: (g) => escapeHtml(tasksText(g.tasksDone, g.tasks)), number: true, hide: "narrow" },
      { title: "By", sort: (g) => g.endDate, cell: (g) => `<span class="ui-note">${escapeHtml(byText(g))}</span>`, number: true },
    ],
    empty: { title: "No goals yet", how: "Make one on the phone; it shows up here after it syncs." },
    create: null,
  });
}
