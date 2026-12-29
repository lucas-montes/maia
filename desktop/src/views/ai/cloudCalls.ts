import { aiApi, type CloudBudget, type ServiceBudget } from "../../lib/aiSetup";
import { formatAddress } from "../../lib/address";
import { escapeHtml } from "../../lib/dom";
import { toast } from "../../lib/overlay";
import { button, emptyList, errorText, problem, stateLabel } from "../../ui/parts";

/* Cloud calls a day: each cloud service's calls today and its daily limit
   (every call to a cloud model counts, whoever made it; a model's own limit
   is set in AI › Models). Shown on the "Read what is left" workflow's page,
   which AI › Scheduled reading opens. `GET /ai/budget`,
   `PUT /ai/services/:service`. */

const POLL_MS = 30_000;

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

function budgetHtml(b: CloudBudget): string {
  const models = formatAddress({ view: "aiModels", item: null });
  const lead = `<p class="ui-note">Every call to a cloud model counts, whoever made it: reading on arrival, Read ▾, Improve with AI, this workflow and a model's Test. Each service has its limit (20 unless set; empty: no limit), and a model may have its own in <a href="${models}">AI › Models</a>. Past one, that model is not asked until midnight; local models are never counted. Today, ${escapeHtml(b.day)}: ${b.total} call${b.total === 1 ? "" : "s"}.</p>`;
  if (!b.services.length) return lead + emptyList("No cloud model", "Only local models are set up, and they are never counted.");
  const rows = b.services.map((s) => {
    const out =
      s.limit !== null && s.used >= s.limit
        ? ` ${stateLabel("waiting", "Used up until midnight")}`
        : s.models.some((m) => m.limit !== null && m.used >= m.limit)
          ? ` ${stateLabel("waiting", "A model is used up")}`
          : "";
    const limit = s.limit === null ? "" : String(s.limit);
    return `<tr><td>${escapeHtml(s.service)}<small>${escapeHtml(modelsWords(s))}</small></td><td class="ui-number">${escapeHtml(usedWords(s.used, s.limit))}${out}</td>
      <td><form class="set-retention" data-service-form data-service="${escapeHtml(s.service)}"><input class="ui-field ui-field-number" type="text" inputmode="numeric" name="callsPerDay" value="${limit}" aria-label="Calls a day to ${escapeHtml(s.service)}" />${button({ label: "Save", submit: true })}${s.set ? "" : "<small>The default</small>"}</form></td></tr>`;
  });
  return `${lead}<div class="set-scroll"><table class="ui-table set-table"><thead><tr><th>Service and its models today</th><th class="ui-number">Today</th><th>Calls a day</th></tr></thead><tbody>${rows.join("")}</tbody></table></div>`;
}

/** The section's body in [box], read again now and then; its closer. */
export function mountCloudCalls(box: HTMLElement): () => void {
  let closed = false;
  let budget: CloudBudget | null = null;
  let failure = "";
  /** A limit is being typed: not drawn over until it is saved. */
  let typing = false;
  let timer = 0;

  const draw = (): void => {
    if (closed || typing) return;
    box.innerHTML = problem(failure) + (budget ? budgetHtml(budget) : "");
  };
  const load = async (): Promise<void> => {
    try {
      budget = await aiApi.budget();
      failure = "";
    } catch (e) {
      failure = `Could not read the cloud calls: ${errorText(e)}`;
    }
    draw();
    window.clearTimeout(timer);
    if (!closed) timer = window.setTimeout(() => void load(), POLL_MS);
  };

  const onInput = (event: Event): void => {
    if ((event.target as HTMLElement).closest("[data-service-form]")) typing = true;
  };
  const onSubmit = (event: Event): void => {
    const form = event.target as HTMLFormElement;
    if (!form.matches("[data-service-form]")) return;
    event.preventDefault();
    const service = form.dataset.service ?? "";
    const limit = readLimit(String(new FormData(form).get("callsPerDay") ?? ""));
    if (limit !== null && typeof limit === "object") {
      toast(limit.error, "err");
      return;
    }
    aiApi
      .setService(service, limit)
      .then(async () => {
        toast(`${service}: ${limit === null ? "no limit" : `${limit} calls a day`}`, "ok");
        typing = false;
        await load();
      })
      .catch((e: unknown) => toast(`Could not save ${service}'s limit: ${errorText(e)}`, "err"));
  };
  box.addEventListener("input", onInput);
  box.addEventListener("submit", onSubmit);
  void load();
  return () => {
    closed = true;
    window.clearTimeout(timer);
    box.removeEventListener("input", onInput);
    box.removeEventListener("submit", onSubmit);
  };
}
