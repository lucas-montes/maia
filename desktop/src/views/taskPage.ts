import { api, type Envelope, type TaskDetail } from "../lib/api";
import { escapeHtml } from "../lib/dom";
import { clockValue, dayValue, parseClock, parseDay, readEvent, type NewEvent } from "../lib/eventForm";
import { describeRecurrence, parseRecurrence } from "../lib/recurrence";
import type { Field, Values } from "../ui/form";
import { mountItemPage, type ItemPage } from "../ui/itemPage";
import { facts, section } from "../ui/parts";

/** The page of one task, which is also what a calendar event is. `newDay` is
 *  the day a new one starts with; `onSaved` hears the day it was saved on. */
export function mountTaskPage(root: HTMLElement, id: string, newDay: number, onSaved: (day: number) => void): () => void {
  const form: NonNullable<ItemPage<TaskDetail>["form"]> = {
    fields: (t) => fields(t, newDay),
    save: async (values, t) => {
      const event = eventOf(values);
      const saved = await unwrap(t ? api.updateEvent(t.id, event) : api.createEvent(event));
      onSaved(event.date);
      return saved.id;
    },
    remove: {
      label: "Delete",
      consequence: () => "It also goes from the phone, at its next sync.",
      run: (t) => unwrap(api.deleteEvent(t.id)),
    },
  };
  const page: ItemPage<TaskDetail> = {
    view: "calendar",
    list: "Calendar",
    noun: "event",
    load: async (taskId) => {
      const res = await api.getTask(taskId);
      if (!res.success && res.error === "Task not found") return null;
      const task = await unwrap(Promise.resolve(res));
      // The phone makes the occurrences of a repeating task, and asks which of
      // them a change is for.
      page.form = task.recurrence || task.seriesId ? null : form;
      return task;
    },
    title: (t) => t.title,
    details,
    form,
  };
  return mountItemPage(root, id, page);
}

async function unwrap<T>(call: Promise<Envelope<T>>): Promise<T> {
  const res = await call;
  if (!res.success || res.data == null) throw new Error(res.error ?? "the server gave no reason");
  return res.data;
}

function fields(t: TaskDetail | null, newDay: number): Field[] {
  const time = (text: string): string | null => (parseClock(text) === null ? "Use a time like 14:30" : null);
  return [
    { name: "title", label: "Title", value: t?.title, required: true },
    {
      name: "day",
      label: "Day",
      type: "date",
      value: dayValue(t ? (t.dueDate ?? t.date) : newDay),
      required: true,
      check: (text) => (parseDay(text) === null ? "Enter a date" : null),
    },
    { name: "start", label: "Start", unit: "optional, like 14:30", value: clockValue(t?.startTimeMinutes), check: time },
    { name: "end", label: "End", unit: "optional", value: clockValue(t?.endTimeMinutes), check: time },
    { name: "notes", label: "Notes", type: "textarea", value: t?.notes },
  ];
}

function eventOf(values: Values): NewEvent {
  const text = (name: string): string => String(values[name] ?? "");
  const result = readEvent({ title: text("title"), day: text("day"), start: text("start"), end: text("end"), notes: text("notes") });
  // Each field was checked on its own, so what is left is start against end.
  if ("errors" in result) throw new Error(Object.values(result.errors).join(". "));
  return result.event;
}

function formatDay(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short", year: "numeric" });
}

function stateWords(t: { done: number; taskStatus: number | null }): string {
  if (t.taskStatus === 2) return "Cancelled";
  return t.taskStatus === 1 || t.done === 1 ? "Done" : "To do";
}

function details(t: TaskDetail): string {
  const rule = parseRecurrence(t.recurrence);
  const names = (items: string[]): string => items.join(", ");
  const time = [t.startTimeMinutes, t.endTimeMinutes].map(clockValue).filter(Boolean).join("–");
  const when = facts([
    ["Day", formatDay(t.dueDate ?? t.date)],
    ["Time", time],
    ["Due at", clockValue(t.dueTimeMinutes)],
    ["Repeats", rule ? describeRecurrence(rule) : null],
    ["State", stateWords(t)],
    ["Tags", names(t.tags.map((x) => x.name))],
  ]);
  const links = [t.workoutName, t.workoutTemplateName].some(Boolean) || t.linkedGoals.length || t.linkedNotes.length;
  return [
    section("When", when),
    t.notes?.trim() ? section("Notes", `<p class="whitespace-pre-wrap">${escapeHtml(t.notes)}</p>`) : "",
    links
      ? section(
          "Linked to",
          facts([
            ["Workout", t.workoutName],
            ["Workout template", t.workoutTemplateName],
            ["Goals", names(t.linkedGoals.map((g) => g.title))],
            ["Notes", names(t.linkedNotes.map((n) => n.title || "Untitled"))],
          ]),
        )
      : "",
    t.series.length ? section("Occurrences", facts(t.series.map((s) => [formatDay(s.date), stateWords(s)]))) : "",
  ].join("");
}
