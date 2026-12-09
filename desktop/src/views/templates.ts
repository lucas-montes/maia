import { formatAddress } from "../lib/address";
import { api, type LastTime, type TemplateDetail, type TemplateExerciseBlock, type TemplateRow } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { describeRecurrence, parseRecurrence } from "../lib/recurrence";
import { dayDate, lastText, plannedText, restText, shortDate } from "../lib/training";
import { mountItemPage } from "../ui/itemPage";
import { mountListPage } from "../ui/listPage";
import { listState } from "../ui/listState";
import { emptyList, facts } from "../ui/parts";

/* Templates are made and changed on the phone (plan desktop-ui-redesign, D15);
   here they are only shown. */

function repeats(json: string | null | undefined): string {
  const rule = parseRecurrence(json);
  return rule ? describeRecurrence(rule) : "Doesn’t repeat";
}

async function load(): Promise<TemplateRow[]> {
  const res = await api.listTemplates();
  if (!res.success || !res.data) throw new Error(res.error ?? "no answer");
  return res.data;
}

function exercisesText(names: string[]): string {
  if (names.length <= 4) return names.join(", ");
  return `${names.slice(0, 3).join(", ")} and ${names.length - 3} more`;
}

// ---- One template ----

function block(b: TemplateExerciseBlock, i: number, last: LastTime | undefined): string {
  const rows = b.sets
    .map((s, k) => {
      const before = last?.sets[k];
      return `<tr><td class="ui-note">${s.setNumber}</td><td>${escapeHtml(plannedText(s) || "–")}</td><td class="ui-note">${escapeHtml(restText(s.restSeconds))}</td><td class="ui-note">${escapeHtml(before ? lastText(before) : "")}</td></tr>`;
    })
    .join("");
  const name = b.exerciseName ?? "Exercise";
  return `<section class="workout-exercise">
    <h2><a href="${escapeHtml(formatAddress({ view: "exercises", item: b.exerciseId }))}">${i + 1}. ${escapeHtml(name)}</a><span class="ui-note">${b.sets.length} set${b.sets.length === 1 ? "" : "s"}</span></h2>
    ${b.notes ? `<p class="ui-note">${escapeHtml(b.notes)}</p>` : ""}
    ${
      b.sets.length
        ? `<table class="ui-table"><thead><tr><th scope="col">Set</th><th scope="col">Planned</th><th scope="col">Rest</th><th scope="col">${last ? `Last time, <a href="${escapeHtml(formatAddress({ view: "workouts", item: last.workoutId }))}">${escapeHtml(shortDate(last.date))}</a>` : "Last time"}</th></tr></thead><tbody>${rows}</tbody></table>`
        : `<p class="ui-note">No sets</p>`
    }
  </section>`;
}

function mountTemplate(root: HTMLElement, id: string): () => void {
  return mountItemPage<TemplateDetail>(root, id, {
    view: "templates",
    list: "Templates",
    noun: "template",
    load: async (template) => {
      const res = await api.getTemplate(template);
      if (!res.success) {
        if (res.error?.endsWith("not found")) return null;
        throw new Error(res.error ?? "no answer");
      }
      return res.data ?? null;
    },
    title: (t) => t.template.name,
    details: (t) => {
      // The list's row has how often it was done; there is none when the page was opened by its address.
      const row = listState<TemplateRow>("templates").rows?.find((r) => r.id === t.template.id);
      return `${facts([
        ["Repeats", repeats(t.template.recurrence)],
        ["Notes", t.template.notes ?? null],
        ["Done", row ? (row.lastDone !== null ? `${row.doneSince} times in 12 weeks, last on ${dayDate(row.lastDone)}` : "Never") : null],
      ])}${t.exercises.length ? `<div class="workout-exercises">${t.exercises.map((b, i) => block(b, i, t.lastTimes?.[b.exerciseId])).join("")}</div>` : emptyList("No exercises", "Add them to this template on the phone.")}`;
    },
    form: null,
  });
}

// ---- The list ----

export function mount(root: HTMLElement, item: string | null): () => void {
  if (item !== null) return mountTemplate(root, item);
  return mountListPage<TemplateRow>(root, {
    view: "templates",
    title: "Templates",
    noun: ["template", "templates"],
    id: (t) => t.id,
    load,
    text: (t) => [t.name, t.notes ?? "", ...t.exercises].join(" "),
    columns: [
      { title: "Template", sort: (t) => t.name, cell: (t) => escapeHtml(t.name) },
      { title: "Exercises", sort: (t) => t.exercises.length, cell: (t) => `<span class="ui-note">${escapeHtml(exercisesText(t.exercises))}</span>`, hide: "medium" },
      { title: "Sets", sort: (t) => t.sets, cell: (t) => String(t.sets), number: true, hide: "narrow" },
      { title: "Repeats", sort: (t) => repeats(t.recurrence), cell: (t) => escapeHtml(repeats(t.recurrence)) },
      { title: "Last done", sort: (t) => t.lastDone, cell: (t) => `<span class="ui-note">${escapeHtml(t.lastDone === null ? "Never" : dayDate(t.lastDone))}</span>`, number: true },
      { title: "Done, 12 weeks", sort: (t) => t.doneSince, cell: (t) => (t.doneSince ? String(t.doneSince) : `<span class="ui-note">–</span>`), number: true, hide: "narrow" },
    ],
    empty: { title: "No templates yet", how: "Make one on the phone; it shows up here after it syncs." },
    create: null,
  });
}
