import Chart, { type ChartOptions } from "chart.js/auto";
import { axisColors, chartAccent, chartMuted } from "../lib/chartTheme";

/* The one chart style: thin marks, a few quiet horizontal lines, straight
   segments, and the exact numbers on hover. Put the canvas in a `.ui-chart`,
   which gives it its height. */

/** A chart on screen: destroy it when its canvas goes. */
export interface DrawnChart {
  destroy(): void;
}

interface Common {
  labels: string[];
  /** A value in words, for the axis and on hover. */
  format: (value: number) => string;
  /** The heading on hover, when the axis label is too short for it. */
  heading?: (index: number) => string;
}

export interface Bars extends Common {
  /** Null leaves a gap. */
  values: (number | null)[];
}

export interface Lines extends Common {
  /** The first is the one that matters; a second is drawn to compare with. */
  series: { name: string; values: (number | null)[] }[];
  /** Starts the axis near the lowest value, where the change is what matters. */
  fromLowest?: boolean;
}

function options(c: Common, named: boolean, beginAtZero: boolean): ChartOptions {
  return {
    responsive: true,
    maintainAspectRatio: false,
    interaction: { mode: "index", intersect: false },
    plugins: {
      legend: { display: false },
      tooltip: {
        displayColors: named,
        callbacks: {
          title: (items) => (items[0] ? (c.heading?.(items[0].dataIndex) ?? items[0].label) : ""),
          label: (item) => {
            const value = c.format(item.parsed.y ?? 0);
            return named ? ` ${item.dataset.label}: ${value}` : value;
          },
        },
      },
    },
    scales: {
      x: { ...axisColors, grid: { display: false }, border: { display: false }, ticks: { ...axisColors.ticks, maxRotation: 0, autoSkipPadding: 12 } },
      y: {
        ...axisColors,
        beginAtZero,
        border: { display: false },
        ticks: { ...axisColors.ticks, maxTicksLimit: 4, callback: (value) => c.format(Number(value)) },
      },
    },
  };
}

export function barChart(canvas: HTMLCanvasElement, c: Bars): DrawnChart {
  return new Chart(canvas, {
    type: "bar",
    data: { labels: c.labels, datasets: [{ data: c.values, backgroundColor: chartAccent, borderRadius: 4, maxBarThickness: 28 }] },
    options: options(c, false, true),
  });
}

export function lineChart(canvas: HTMLCanvasElement, c: Lines): DrawnChart {
  const datasets = c.series.map(
    (s, i) => ({
      label: s.name,
      data: s.values,
      borderColor: i ? chartMuted : chartAccent,
      backgroundColor: i ? chartMuted : chartAccent,
      borderWidth: i ? 1.5 : 2.5,
      pointRadius: 0,
      pointHoverRadius: 4,
      // The main line is drawn over the one it is compared with.
      order: i,
    }),
  );
  return new Chart(canvas, { type: "line", data: { labels: c.labels, datasets }, options: options(c, c.series.length > 1, !c.fromLowest) });
}
