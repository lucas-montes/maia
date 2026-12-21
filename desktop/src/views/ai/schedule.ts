import { aiApi, runWords, type Schedule, type ScheduleState, type ScheduledRun, type ServiceBudget, type Strategy } from "../../lib/aiSetup";
import { formatAddress } from "../../lib/address";
import { escapeHtml } from "../../lib/dom";
import { toast } from "../../lib/overlay";
import { when } from "../../lib/syncText";
import { PAGE_SIZE, PAGE_SIZES } from "../../ui/listState";
import { pagerHtml, wirePager } from "../../ui/pager";
import { button, emptyList, errorText, problem, stateLabel } from "../../ui/parts";

/* AI › Scheduled reading: which strategy reads each kind in the window, the
   window and the tries, the day's cloud calls per service with each
   service's limit (every call to a cloud model counts, whoever made it; a
   model's own limit is set in AI › Models), Run now, and the runs. The server's
   `/ai/schedule` routes; context/receipts/reading.md#scheduled-reading. */

const POLL_MS = 30_000;
const POLL_RUNNING_MS = 3_000;

/** The runs table's page, kept between visits. */
let page = 0;
let perPage = PAGE_SIZE;

/** `HH:MM` as minutes, or null. */
export function minutesOf(time: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(time.trim());
  if (!m) return null;
  const [h, min] = [Number(m[1]), Number(m[2])];
  return h < 24 && min < 60 ? h * 60 + min : null;
}

/** The window in words: "02:00 to 06:00, 4 hours". */
export function windowWords(start: string, end: string): string {
  const [a, b] = [minutesOf(start), minutesOf(end)];
  if (a === null || b === null) return "";
  if (a === b) return "All day";
  const length = (b - a + 1440) % 1440;
  const hours = length / 60;
  const said = Number.isInteger(hours) ? `${hours} hour${hours === 1 ? "" : "s"}` : `${Math.floor(hours)} h ${length % 60} min`;
  return `${start} to ${end}, ${said}${b < a ? ", over midnight" : ""}`;
}

/** What the schedule form holds, checked; an error message otherwise. */
export function readSchedule(raw: Record<string, string>): Schedule | string {
  const start = (raw.start ?? "").trim();
  const end = (raw.end ?? "").trim();
  if (minutesOf(start) === null) return "The window opens at a time like 02:00";
  if (minutesOf(end) === null) return "The window closes at a time like 06:00";
  const tries = Number.parseInt(raw.maxTries ?? "", 10);
  if (!(tries >= 1 && tries <= 20) || String(tries) !== (raw.maxTries ?? "").trim()) return "Tries are 1 to 20";
  return {
    receipt: raw.receipt || null,
    statement: raw.statement || null,
    start,
    end,
    maxTries: tries,
  };
}

/** Calls a day as typed: a whole number, null when empty (no limit), or why not. */
export function readLimit(text: string): number | null | { error: string } {
  const t = text.trim();
  if (t === "") return null;
  const n = Number.parseInt(t, 10);
  return n >= 0 && String(n) === t ? n : { error: "Calls a day are a whole number, or empty for no limit" };
}

/** Used against a limit: "3 of 20", "3, no limit". */
export function usedWords(used: number, limit: number | null): string {
  return limit === null ? `${used}, no limit` : `${used} of ${limit}`;
}

/** A service's models with their calls today and their own limits. */
export function modelsWords(s: ServiceBudget): string {
  return s.models.map((m) => `${m.id} ${usedWords(m.used, m.limit).replace(", no limit", "")}`).join(", ");
}

export function mountSchedule(body: HTMLElement, say: (message: string) => void): () => void {
  let closed = false;
  let state: ScheduleState | null = null;
  let strategies: Strategy[] = [];
  let runs: { runs: ScheduledRun[]; total: number } | null = null;
  /** The form was changed and not saved: it is not drawn over. */
  let dirty = false;
  /** A service's limit is being typed: the page is not drawn over it. */
  let typing = false;
  let drawn = "";
  let timer = 0;

  const fail = (e: unknown): void => {
    if (!closed) say(errorText(e));
  };

  const load = async (): Promise<void> => {
    try {
      const [s, all, r] = await Promise.all([aiApi.schedule(), aiApi.strategies(), aiApi.runs(page, perPage)]);
      state = s;
      strategies = all.strategies;
      runs = r;
      say("");
    } catch (e) {
      fail(`Could not read the schedule: ${errorText(e)}`);
    }
    draw();
    schedule();
  };

  /** Read again soon while a run goes, else now and then. */
  const schedule = (): void => {
    window.clearTimeout(timer);
    if (closed) return;
    timer = window.setTimeout(() => void load(), state?.running ? POLL_RUNNING_MS : POLL_MS);
  };

  const pick = (kind: "receipt" | "statement", chosen: string | null): string => {
    const mine = strategies.filter((s) => s.kind === kind);
    const noun = kind === "receipt" ? "receipts" : "statements";
    return `<select class="ui-field" name="${kind}" aria-label="The strategy that reads ${noun} in the window"><option value="">None: ${noun} are not read</option>${mine
      .map((s) => `<option value="${escapeHtml(s.id)}"${s.id === chosen ? " selected" : ""}>${escapeHtml(s.name)}</option>`)
      .join("")}</select>`;
  };

  const formHtml = (s: Schedule): string => {
    const field = (name: string, value: string, label: string, width = "ui-field-number"): string =>
      `<input class="ui-field ${width}" type="text" name="${name}" value="${escapeHtml(value)}" aria-label="${escapeHtml(label)}" />`;
    return `<form class="set-block set-form" data-schedule-form>
      <div class="set-block-head"><div><h3>What it reads, and when</h3><p>Each night, receipts and statement PDFs that failed, wait for review or were never read are read again with the strategy chosen here. A strategy reads a document once, until its steps change; one that keeps failing is tried up to the tries. Reading on arrival is not changed.</p></div>
        <span class="ui-actions">${button({ label: dirty ? "Save" : "Saved", kind: "main", submit: true, disabled: !dirty })}</span></div>
      <div class="set-row"><span>Receipts</span><span>${pick("receipt", s.receipt)}</span><span></span></div>
      <div class="set-row"><span>Statements</span><span>${pick("statement", s.statement)}<small>Firstrade PDFs. One whose reading you fixed is left alone.</small></span><span></span></div>
      <div class="set-row"><span>Window</span><span><span class="set-retention"><label>From ${field("start", s.start, "The window opens at")}</label><label>to ${field("end", s.end, "The window closes at")}</label></span><small>${escapeHtml(windowWords(s.start, s.end))}. Local time. No document is started once it closes; the same time twice is all day.</small></span><span></span></div>
      <div class="set-row"><span>Tries</span><span><span class="set-retention"><label>${field("maxTries", String(s.maxTries), "Tries for a document that keeps failing")} for a document that keeps failing</label></span><small>A try that failed only because a daily cloud limit was reached is not counted.</small></span><span></span></div>
    </form>`;
  };

  const budgetHtml = (b: ScheduleState["budget"]): string => {
    const models = formatAddress({ view: "aiModels", item: null });
    const head = `<div class="set-block-head"><div><h3>Cloud calls a day</h3><p>Every call to a cloud model counts, whoever made it: reading on arrival, Read ▾, Improve with AI, the scheduled reading and a model's Test. Each service has its limit (20 unless set; empty: no limit), and a model may have its own in <a href="${models}">AI › Models</a>. Past one, that model is not asked until midnight; local models are never counted. Today, ${escapeHtml(b.day)}: ${b.total} call${b.total === 1 ? "" : "s"}.</p></div></div>`;
    if (!b.services.length) return `<div class="set-block">${head}${emptyList("No cloud model", "Only local models are set up, and they are never counted.")}</div>`;
    const rows = b.services.map((s) => {
      const out = s.limit !== null && s.used >= s.limit ? ` ${stateLabel("waiting", "Used up until midnight")}` : s.models.some((m) => m.limit !== null && m.used >= m.limit) ? ` ${stateLabel("waiting", "A model is used up")}` : "";
      const limit = s.limit === null ? "" : String(s.limit);
      return `<tr><td>${escapeHtml(s.service)}<small>${escapeHtml(modelsWords(s))}</small></td><td class="ui-number">${escapeHtml(usedWords(s.used, s.limit))}${out}</td>
        <td><form class="set-retention" data-service-form data-service="${escapeHtml(s.service)}"><input class="ui-field ui-field-number" type="text" inputmode="numeric" name="callsPerDay" value="${limit}" aria-label="Calls a day to ${escapeHtml(s.service)}" />${button({ label: "Save", submit: true })}${s.set ? "" : "<small>The default</small>"}</form></td></tr>`;
    });
    return `<div class="set-block">${head}<div class="set-scroll"><table class="ui-table set-table"><thead><tr><th>Service and its models today</th><th class="ui-number">Today</th><th>Calls a day</th></tr></thead><tbody>${rows.join("")}</tbody></table></div></div>`;
  };

  const runsHtml = (s: ScheduleState): string => {
    const r = s.running;
    const going = r
      ? `<p class="set-counts">${stateLabel("busy", r.kind ? `Reading ${r.kind === "receipt" ? "receipts" : "statements"}: ${r.done} of ${r.total}` : "Starting")} <small>Started ${escapeHtml(when(r.startedAt))}${r.trigger === "window" ? " by the window" : ""}</small></p>`
      : "";
    const none = !s.schedule.receipt && !s.schedule.statement;
    const list = runs?.runs ?? [];
    const rows = list.map((run) => {
      const took = run.endedAt ? Math.max(0, Math.round((run.endedAt - run.startedAt) / 60_000)) : null;
      const status = !run.endedAt ? stateLabel("busy", "Going") : run.summary?.stopped === "budget" ? stateLabel("waiting", "Cloud limits reached") : run.summary?.stopped === "resting" ? stateLabel("waiting", "Models resting") : run.summary?.interrupted ? stateLabel("failed", "Cut short") : stateLabel("done", "Done");
      return `<tr><td class="set-when">${escapeHtml(when(run.startedAt))}</td><td>${run.trigger === "window" ? "Window" : "Run now"}</td><td class="ui-number">${took === null ? "–" : `${took} min`}</td><td>${status}</td><td>${escapeHtml(runWords(run))}</td></tr>`;
    });
    const pages = Math.max(1, Math.ceil((runs?.total ?? 0) / perPage));
    const table = rows.length
      ? `<div class="set-scroll"><table class="ui-table set-table"><thead><tr><th>Started</th><th>By</th><th class="ui-number">Took</th><th>State</th><th>What happened</th></tr></thead><tbody>${rows.join("")}</tbody></table></div>${pagerHtml(page, pages, runs?.total ?? 0, perPage, PAGE_SIZES)}`
      : emptyList("No runs yet", none ? "Choose a strategy above: the window then reads with it each night." : `The window reads next at ${s.schedule.start}, or press Run now.`);
    return `<div class="set-block"><div class="set-block-head"><div><h3>Runs</h3><p>Each run, its summary is also sent as a desktop notification. Receipt matching runs after it.</p></div>
      ${button({ label: "Run now", action: "run-now", disabled: none || Boolean(r) || dirty, hint: none ? "Choose a strategy first" : dirty ? "Save first" : "Read now, outside the window, under the same rules and budget" })}</div>
      ${going}${table}</div>`;
  };

  const draw = (): void => {
    if (closed || !state || typing) return;
    // Not while the form is being changed: it would be drawn over what was typed.
    const form = body.querySelector<HTMLFormElement>("[data-schedule-form]");
    const html = `<div class="set-models">${formHtml(state.schedule)}${budgetHtml(state.budget)}${runsHtml(state)}</div>`;
    if (html === drawn) return;
    if (dirty && form) {
      const rest = document.createElement("div");
      rest.innerHTML = `${budgetHtml(state.budget)}${runsHtml(state)}`;
      const holder = form.parentElement!;
      [...holder.children].filter((c) => c !== form).forEach((c) => c.remove());
      holder.append(...rest.children);
      return;
    }
    drawn = html;
    body.innerHTML = html;
  };

  const values = (form: HTMLFormElement): Record<string, string> => Object.fromEntries([...new FormData(form).entries()].map(([k, v]) => [k, String(v)]));

  body.addEventListener("input", (event) => {
    const target = event.target as HTMLElement;
    if (target.closest("[data-service-form]")) {
      // A limit being typed: not drawn over until it is saved.
      typing = true;
      return;
    }
    if (!target.closest("[data-schedule-form]") || dirty) return;
    dirty = true;
    const save = body.querySelector<HTMLButtonElement>("[data-schedule-form] button[type='submit']");
    if (save) {
      save.disabled = false;
      save.textContent = "Save";
    }
    const run = body.querySelector<HTMLButtonElement>("[data-action='run-now']");
    if (run) run.disabled = true;
  });
  /** Says why the form was not saved, keeping what was typed. */
  const formSays = (form: HTMLFormElement, message: string): void => {
    form.querySelector("[data-form-problem]")?.remove();
    form.querySelector(".set-block-head")?.insertAdjacentHTML("afterend", `<div data-form-problem>${problem(message)}</div>`);
  };

  body.addEventListener("submit", (event) => {
    const form = event.target as HTMLFormElement;
    if (form.matches("[data-service-form]")) {
      event.preventDefault();
      const service = form.dataset.service ?? "";
      const limit = readLimit(String(new FormData(form).get("callsPerDay") ?? ""));
      if (limit !== null && typeof limit === "object") return say(limit.error);
      aiApi
        .setService(service, limit)
        .then(async () => {
          toast(`${service}: ${limit === null ? "no limit" : `${limit} calls a day`}`, "ok");
          typing = false;
          drawn = "";
          await load();
        })
        .catch((e) => say(`Could not save ${service}'s limit: ${errorText(e)}`));
      return;
    }
    if (!form.matches("[data-schedule-form]")) return;
    event.preventDefault();
    const read = readSchedule(values(form));
    if (typeof read === "string") return formSays(form, read);
    aiApi
      .setSchedule(read)
      .then(async () => {
        toast("Schedule saved", "ok");
        dirty = false;
        drawn = "";
        await load();
      })
      .catch((e) => formSays(form, errorText(e)));
  });

  body.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action='run-now']");
    if (!target) return;
    target.disabled = true;
    aiApi
      .runNow()
      .then(async () => {
        toast("Reading now", "ok");
        await load();
      })
      .catch((e) => {
        fail(`Could not start: ${errorText(e)}`);
        target.disabled = false;
      });
  });

  const unwire = wirePager(body, {
    turn: (n) => {
      page = n;
      void load();
    },
    resize: (size) => {
      perPage = size;
      page = 0;
      void load();
    },
    pages: () => Math.max(1, Math.ceil((runs?.total ?? 0) / perPage)),
  });

  void load();
  return () => {
    closed = true;
    window.clearTimeout(timer);
    unwire();
  };
}
