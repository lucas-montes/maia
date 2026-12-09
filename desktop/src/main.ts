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
// Ctrl+= / Ctrl+- to zoom in/out, Ctrl+0 to reset. The level is remembered
// between runs.
const ZOOM_KEY = "maia.zoom";
let currentZoom = 1.0;

function setZoom(level: number): void {
  // Round to one decimal so repeated steps don't drift (1 + 0.1 * 3 ≠ 1.3).
  currentZoom = Math.round(Math.min(2, Math.max(0.5, level)) * 10) / 10;
  document.documentElement.style.setProperty("--zoom-level", String(currentZoom));
  localStorage.setItem(ZOOM_KEY, String(currentZoom));
}

const savedZoom = Number(localStorage.getItem(ZOOM_KEY));
if (savedZoom) setZoom(savedZoom);

document.addEventListener("keydown", (e) => {
  if (!e.ctrlKey && !e.metaKey) return;
  const target = e.target as HTMLElement;
  if (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable) return;

  if (e.key === "=" || e.key === "+") {
    e.preventDefault();
    setZoom(currentZoom + 0.1);
  } else if (e.key === "-") {
    e.preventDefault();
    setZoom(currentZoom - 0.1);
  } else if (e.key === "0") {
    e.preventDefault();
    setZoom(1);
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
