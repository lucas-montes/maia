import "./app.css";
import { startRouter } from "./router";
import { routes } from "./views";
import { mountShell } from "./shell/shell";
import { initOverlays } from "./lib/overlay";
import { initAppearance } from "./lib/appearance";
import { followPalette } from "./lib/chartTheme";

// Before anything draws: the stylesheet has no colors of its own.
initAppearance();
followPalette();

/**
 * Bootstrap. The shell is mounted once; the router swaps only the main outlet
 * from here on.
 */
window.addEventListener("DOMContentLoaded", () => {
  const appRoot = document.getElementById("app");
  if (!appRoot) throw new Error("Maia app root is missing");

  initOverlays();
  const outlet = mountShell(appRoot);
  if (import.meta.env.DEV) {
    // The shared parts on made-up data, at #/parts.
    void import("./ui/demo").then(({ demoRoutes }) => startRouter(outlet, { ...routes, ...demoRoutes }));
  } else {
    startRouter(outlet, routes);
  }
});

// Zoom via CSS custom property on :root — scales all rem units proportionally.
// Ctrl+= / Ctrl+- to zoom in/out, Ctrl+0 to reset.
let currentZoom = 1.0;
document.addEventListener("keydown", (e) => {
  if (!e.ctrlKey && !e.metaKey) return;
  const target = e.target as HTMLElement;
  if (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable) return;

  const step = 0.1;
  const minZoom = 0.5;
  const maxZoom = 2.0;

  if (e.key === "=" || e.key === "+") {
    e.preventDefault();
    currentZoom = Math.min(maxZoom, currentZoom + step);
    document.documentElement.style.setProperty("--zoom-level", String(currentZoom));
  } else if (e.key === "-") {
    e.preventDefault();
    currentZoom = Math.max(minZoom, currentZoom - step);
    document.documentElement.style.setProperty("--zoom-level", String(currentZoom));
  } else if (e.key === "0") {
    e.preventDefault();
    currentZoom = 1.0;
    document.documentElement.style.setProperty("--zoom-level", "1");
  }
});

// Global nav shortcut: any element with a data-nav attribute navigates via the
// hash router without a full re-render.
document.addEventListener("click", (event) => {
  const target = (event.target as HTMLElement).closest<HTMLElement>("[data-nav]");
  if (target?.dataset.nav) {
    window.location.hash = `#/${target.dataset.nav}`;
  }
});
