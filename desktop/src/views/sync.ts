import QRCode from "qrcode";
import { api, type SyncInfo } from "../lib/api";
import { el, escapeHtml } from "../lib/dom";
import { syncAtom } from "../lib/stores";
import { button, errorText, notice, problem, section, stateLabel } from "../ui/parts";

/** The JSON a phone scans to pair with this server. */
function pairingPayload(url: string, apiKey: string): string {
  return JSON.stringify({ url, apiKey, version: 1 });
}

const REFRESH_MS = 10_000;

/** Sync: whether the server answers, and what a phone needs to pair with it. */
export function mount(root: HTMLElement): () => void {
  const view = el(`
    <div class="ui-page">
      <header class="ui-head"><h1>Sync</h1>${button({ label: "Refresh", action: "refresh" })}</header>
      <div data-slot="problem"></div>
      <div class="ui-details"></div>
    </div>`);
  root.replaceChildren(view);
  let drawn = "";
  let copies: Record<string, string> = {};

  const render = async (info: SyncInfo | null): Promise<void> => {
    // Read every few seconds: redrawn only when something changed.
    const key = JSON.stringify(info);
    if (!info || key === drawn) return;
    drawn = key;
    const url = info.lanUrl || info.localUrl;
    const payload = pairingPayload(url, info.apiKey);
    copies = { address: url, key: info.apiKey, payload };
    const qr = info.apiKey ? await QRCode.toDataURL(payload, { width: 180, margin: 1 }).catch(() => "") : "";
    if (drawn !== key) return;

    const row = (label: string, name: string): string =>
      `<dt>${label}</dt><dd>${escapeHtml(copies[name] || "None")} ${copies[name] ? button({ label: "Copy", action: "copy", data: { copy: name } }) : ""}</dd>`;
    const reachable = info.lanIp && info.lanIp !== "127.0.0.1";
    view.querySelector(".ui-details")!.innerHTML =
      section(
        "Server",
        `<dl class="ui-facts"><dt>Status</dt><dd>${info.isListening ? stateLabel("done", "Running") : stateLabel("failed", "Does not answer")}</dd><dt>Port</dt><dd>${info.port || "?"}</dd></dl>
        ${info.isListening ? "" : notice("You can still look at everything. Nothing can be saved until the server is back.")}`,
      ) +
      section(
        "Pair a phone",
        `${qr ? `<img src="${qr}" alt="Pairing code to scan with the phone" width="180" height="180" style="border-radius: 0.5rem" />` : notice("No pairing code: the server has no API key. Set one in Settings › Server.")}
        ${reachable ? "" : notice("This address only works on this computer. Connect to the network, then refresh.")}
        <dl class="ui-facts">${row("Address", "address")}${row("API key", "key")}${row("Both, as JSON", "payload")}</dl>`,
      );
  };

  const load = async (): Promise<void> => {
    let failure = "";
    try {
      syncAtom.set({ ...syncAtom.get(), info: await api.syncInfo() });
    } catch (e) {
      failure = `Could not check the server: ${errorText(e)}`;
    }
    view.querySelector("[data-slot='problem']")!.innerHTML = problem(failure);
  };

  view.addEventListener("click", async (event) => {
    const target = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-action]");
    if (target?.dataset.action === "refresh") {
      target.disabled = true;
      await load();
      target.disabled = false;
    } else if (target?.dataset.action === "copy") {
      await navigator.clipboard.writeText(copies[target.dataset.copy!]);
      target.textContent = "Copied";
      window.setTimeout(() => (target.textContent = "Copy"), 2000);
    }
  });

  const unsub = syncAtom.subscribe(({ info }) => void render(info));
  void load();
  const interval = window.setInterval(() => void load(), REFRESH_MS);
  return () => {
    window.clearInterval(interval);
    unsub();
  };
}
