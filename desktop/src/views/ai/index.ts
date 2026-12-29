import { el, escapeHtml } from "../../lib/dom";
import type { ViewModule } from "../../router";
import { problem } from "../../ui/parts";
import { mountModels, type Tab } from "./models";
import { READ_WHAT_IS_LEFT } from "../../lib/workflows";
import * as workflows from "../workflows";

/* The AI group in the sidebar: each page is one part of the server's
   `/ai/*` routes, laid out like a Settings section without the list. Every
   change is sent at once and applied by the server without a restart. */

/** A page with a title, a lead line, a problem line and its body. */
function page(title: string, lead: string, mountBody: (body: HTMLElement, say: (message: string) => void) => () => void): ViewModule {
  return {
    mount(root) {
      const view = el(`
        <div class="set-page">
          <div class="set-main">
            <header><h1>${escapeHtml(title)}</h1><span class="ui-note">${escapeHtml(lead)}</span></header>
            <div data-slot="problem"></div>
            <div data-slot="body"></div>
          </div>
        </div>`);
      root.replaceChildren(view);
      const slot = (name: string): HTMLElement => view.querySelector(`[data-slot='${name}']`) as HTMLElement;
      const say = (message: string): void => {
        slot("problem").innerHTML = problem(message);
      };
      return mountBody(slot("body"), say);
    },
  };
}

function part(tab: Tab, title: string, lead: string): ViewModule {
  return page(title, lead, (body, say) => {
    const mounted = mountModels(body, { say, changed: () => {} }, tab);
    return () => mounted.close();
  });
}

export const aiStrategies = part("reading", "Strategies", "The steps that read receipts and statements, and the routes that match receipts. Changes apply at once");
export const aiModels = part("models", "Models", "Every model the server can call. Changes apply at once");
export const aiTrust = part("trust", "Field trust", "Which model's answer each group of a receipt's fields comes from");
export const aiErrors = part("errors", "Model errors", "Failed calls, values the cleaning fixed and failed checks");
/** The seeded workflow "Read what is left": its page, with the cloud calls
 *  a day under its runs. */
export const aiSchedule: ViewModule = {
  mount: (root) => workflows.mount(root, READ_WHAT_IS_LEFT),
};
