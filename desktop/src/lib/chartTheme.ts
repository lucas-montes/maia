import Chart from "chart.js/auto";
import { mix, withAlpha } from "./palettes";
import { appearanceAtom } from "./appearance";
import { paletteAtom, uiColors } from "./theme";

/* Chart colors as functions: Chart.js calls them each time it draws, so a chart
   takes a new palette on its next update instead of being rebuilt. */

export const chartAccent = (): string => paletteAtom.get().accent;
export const chartFill = (): string => withAlpha(paletteAtom.get().accent, 0.15);
export const chartMuted = (): string => uiColors(paletteAtom.get()).quiet;
/** The text color, for the one line that matters most over colored bars. */
export const chartInk = (): string => paletteAtom.get().fg;
const chartGrid = (): string => uiColors(paletteAtom.get()).hairline;

/** Data color `index`, and the same one dimmed for what is past. */
export const dataColor = (index: number) => (): string => uiColors(paletteAtom.get()).data[index];
export const pastColor = (index: number) => (): string => mix(paletteAtom.get().bg, uiColors(paletteAtom.get()).data[index], 0.42);

export const axisColors = { ticks: { color: chartMuted }, grid: { color: chartGrid } };

/** Redraws every chart on screen when the palette changes. */
export function followPalette(): void {
  // Legends and titles take the default color; Chart.js resolves a function here
  // like anywhere else, though its types only admit a string.
  Chart.defaults.color = chartMuted as unknown as string;
  const animation = Chart.defaults.animation;
  appearanceAtom.subscribe(({ system }) => {
    Chart.defaults.animation = system.reducedMotion ? false : animation;
  });
  paletteAtom.listen(() => {
    for (const chart of Object.values(Chart.instances)) chart.update("none");
  });
}
