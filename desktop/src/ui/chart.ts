import Chart, { type ChartOptions, type Plugin } from "chart.js/auto";
import { axisColors, chartAccent, chartFill, chartInk, chartMuted, dataColor, pastColor } from "../lib/chartTheme";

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

/** What `glanceBars` and `glanceLine` leave out: the axes. The page says in words
 *  what the chart spans, and the numbers are on hover. */
function bare(o: ChartOptions): ChartOptions {
  return { ...o, layout: { padding: { top: 4 } }, scales: { x: { display: false }, y: { display: false, beginAtZero: true } } };
}

/** A dashed line across the whole chart at `value`: the usual level. */
function usualLine(value: number | null): Plugin {
  return {
    id: "usual",
    afterDatasetsDraw({ ctx, chartArea, scales }) {
      if (value === null) return;
      const y = Math.round(scales.y.getPixelForValue(value)) + 0.5;
      ctx.save();
      ctx.strokeStyle = chartMuted();
      ctx.setLineDash([3, 4]);
      ctx.beginPath();
      ctx.moveTo(chartArea.left, y);
      ctx.lineTo(chartArea.right, y);
      ctx.stroke();
      ctx.restore();
    },
  };
}

/** Bars to take in at a glance: the last one is now, in full color, the rest is
 *  past. `color` is the data color. */
export function glanceBars(canvas: HTMLCanvasElement, c: Bars & { color: number; usual: number | null }): DrawnChart {
  const now = c.values.length - 1;
  return new Chart(canvas, {
    type: "bar",
    data: {
      labels: c.labels,
      datasets: [{ data: c.values, backgroundColor: (x: { dataIndex: number }) => (x.dataIndex === now ? dataColor(c.color)() : pastColor(c.color)()), borderRadius: 3, categoryPercentage: 1, barPercentage: 0.82, minBarLength: 2 }],
    },
    options: bare(options(c, false, true)),
    plugins: [usualLine(c.usual)],
  });
}

/** A line to take in at a glance, over the quiet one it is compared with. */
export function glanceLine(canvas: HTMLCanvasElement, c: Lines): DrawnChart {
  const datasets = c.series.map((s, i) => ({
    label: s.name,
    data: s.values,
    borderColor: i ? chartMuted : chartAccent,
    backgroundColor: i ? chartMuted : chartFill,
    borderWidth: i ? 1.25 : 2.5,
    fill: i === 0,
    pointRadius: 0,
    pointHoverRadius: 4,
    order: i,
  }));
  return new Chart(canvas, { type: "line", data: { labels: c.labels, datasets }, options: bare(options(c, true, true)) });
}

export interface DatedLine {
  /** Oldest first; `words` is the value on hover. */
  points: { date: number; value: number; words: string }[];
  from: number;
  to: number;
  format: (value: number) => string;
  /** False: a dot on the latest point only. */
  dots?: boolean;
  /** A tint under the line. */
  fill?: boolean;
  /** Quiet dots behind the line, such as the values it averages. */
  around?: { date: number; value: number }[];
}

/** A line over real dates, so a break shows as one, with a dot per value and the
 *  latest one larger. The axis names the months. */
export function datedLine(canvas: HTMLCanvasElement, c: DatedLine): DrawnChart {
  const months: { value: number }[] = [];
  const first = new Date(c.from);
  for (let i = 1; ; i++) {
    const start = new Date(first.getFullYear(), first.getMonth() + i, 1).getTime();
    if (start > c.to) break;
    months.push({ value: start });
  }
  const latest = c.points.length - 1;
  const o = options({ labels: [], format: c.format }, false, false);
  return new Chart(canvas, {
    type: "line",
    data: {
      datasets: [
        {
          data: c.points.map((p) => ({ x: p.date, y: p.value })),
          borderColor: chartAccent,
          backgroundColor: c.fill ? chartFill : chartAccent,
          pointBackgroundColor: chartAccent,
          borderWidth: 2.5,
          pointRadius: (x: { dataIndex: number }) => (x.dataIndex === latest ? 5 : c.dots === false ? 0 : 2.5),
          fill: c.fill ?? false,
          pointHoverRadius: 5,
          clip: false,
        },
        ...(c.around
          ? [
              {
                data: c.around.map((p) => ({ x: p.date, y: p.value })),
                showLine: false,
                pointRadius: 2,
                pointHoverRadius: 2,
                pointBackgroundColor: chartMuted,
                borderColor: chartMuted,
                order: 1,
              },
            ]
          : []),
      ],
    },
    options: {
      ...o,
      interaction: { mode: "nearest", axis: "x", intersect: false },
      plugins: {
        ...o.plugins,
        tooltip: {
          displayColors: false,
          filter: (item) => item.datasetIndex === 0,
          callbacks: {
            title: (items) => (items[0] ? new Date(c.points[items[0].dataIndex].date).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" }) : ""),
            label: (item) => c.points[item.dataIndex].words,
          },
        },
      },
      scales: {
        x: {
          type: "linear",
          min: c.from,
          max: c.to,
          grid: { display: false },
          border: { display: false },
          afterBuildTicks: (axis) => {
            axis.ticks = months;
          },
          ticks: { ...axisColors.ticks, maxRotation: 0, callback: (value) => new Date(Number(value)).toLocaleDateString(undefined, { month: "short" }) },
        },
        y: { ...o.scales?.y, grace: "10%" },
      },
    },
  });
}

export interface Paths {
  /** From now (0) on, a value a month. */
  base: { name: string; values: number[] };
  /** Each in data color `color`; shorter ones stop early. */
  series: { name: string; values: number[]; color: number }[];
  format: (value: number) => string;
}

/** Lines over the months ahead: the base as a quiet dashed line, the rest in
 *  their colors over it. The axis names every twelfth month. */
export function pathsChart(canvas: HTMLCanvasElement, c: Paths): DrawnChart {
  const months = Math.max(c.base.values.length, ...c.series.map((s) => s.values.length)) - 1;
  const labels = Array.from({ length: months + 1 }, (_, i) => String(i));
  const heading = (i: number): string => (i === 0 ? "Today" : `In ${i} month${i === 1 ? "" : "s"}`);
  const o = options({ labels, format: c.format, heading }, true, false);
  return new Chart(canvas, {
    type: "line",
    data: {
      labels,
      datasets: [
        ...c.series.map((s) => ({ label: s.name, data: s.values, borderColor: dataColor(s.color), backgroundColor: dataColor(s.color), borderWidth: 2.5, pointRadius: 0, pointHoverRadius: 4 })),
        { label: c.base.name, data: c.base.values, borderColor: chartMuted, backgroundColor: chartMuted, borderWidth: 2, borderDash: [6, 5], pointRadius: 0, pointHoverRadius: 4 },
      ],
    },
    options: {
      ...o,
      scales: {
        ...o.scales,
        x: { ...o.scales?.x, ticks: { ...axisColors.ticks, maxRotation: 0, autoSkip: false, callback: (_v, i) => (i % 12 === 0 ? (i === 0 ? "Today" : `${i} months`) : null) } },
        y: { ...o.scales?.y, grace: "8%" },
      },
    },
  });
}

export interface Stacked extends Common {
  /** Bottom first, each in data color `color`; null leaves a gap. `words` is
   *  the part on hover. */
  stacks: { name: string; color: number; values: (number | null)[]; words: (index: number) => string }[];
  /** A line over the bars in the text color, such as their trend. */
  line?: { name: string; values: (number | null)[] };
  /** A dashed line across at this value. */
  usual?: number | null;
  /** Under the parts on hover, such as their total. */
  footer?: (index: number) => string;
  /** A bar drawn quieter, such as today while it is not over. */
  faint?: number;
}

/** Bars made of parts, such as a day's calories from protein, carbs and fat,
 *  with an optional line over them. The axes are drawn: this chart is read, not
 *  glanced at. */
export function stackedBars(canvas: HTMLCanvasElement, c: Stacked): DrawnChart {
  const o = options(c, true, true);
  const line = c.line
    ? [{ type: "line" as const, label: c.line.name, data: c.line.values, borderColor: chartInk, backgroundColor: chartInk, borderWidth: 2.5, pointRadius: 0, pointHoverRadius: 4, stack: "line", order: 0 }]
    : [];
  const bars = c.stacks.map((s) => ({
    type: "bar" as const,
    label: s.name,
    data: s.values,
    backgroundColor: (x: { dataIndex: number }) => (x.dataIndex === c.faint ? pastColor(s.color)() : dataColor(s.color)()),
    stack: "bars",
    order: 1,
    categoryPercentage: 1,
    barPercentage: 0.8,
  }));
  return new Chart(canvas, {
    type: "bar",
    data: { labels: c.labels, datasets: [...line, ...bars] as never },
    options: {
      ...o,
      plugins: {
        ...o.plugins,
        tooltip: {
          displayColors: true,
          callbacks: {
            title: (items) => (items[0] ? (c.heading?.(items[0].dataIndex) ?? items[0].label) : ""),
            label: (item) => {
              const stack = c.stacks.find((s) => s.name === item.dataset.label);
              return stack ? ` ${stack.words(item.dataIndex)}` : ` ${item.dataset.label}: ${c.format(item.parsed.y ?? 0)}`;
            },
            footer: (items) => (items[0] && c.footer ? c.footer(items[0].dataIndex) : ""),
          },
        },
      },
      scales: {
        x: { ...o.scales?.x, stacked: true },
        y: { ...o.scales?.y, stacked: true },
      },
    },
    plugins: [usualLine(c.usual ?? null)],
  });
}

export interface LaneSeries {
  name: string;
  /** Bars, a line, or dots without a line (such as weigh-ins). */
  kind: "bar" | "line" | "dots";
  /** Null leaves a gap. */
  values: (number | null)[];
  color: () => string;
  dashed?: boolean;
}

export interface Lane {
  name: string;
  /** Its share of the height. */
  weight: number;
  format: (value: number) => string;
  series: LaneSeries[];
  /** Bars on top of each other, such as shares of a whole. */
  stacked?: boolean;
  /** Starts the axis near the lowest value, where the change is what matters. */
  fromLowest?: boolean;
  max?: number;
}

export interface Lanes {
  labels: string[];
  /** Top first. They share the time axis and one line for the day pointed at. */
  lanes: Lane[];
  /** The point under the pointer, or null once it leaves. */
  onPoint: (index: number | null) => void;
}

/** Lanes on one time axis: each kind of value on its own scale, so a kcal, a
 *  kg and a euro are never read against each other, and one line across them
 *  all for the day pointed at. The page says that day's values. */
export function laneChart(canvas: HTMLCanvasElement, c: Lanes): DrawnChart {
  let pointed: number | null = null;
  const dayLine: Plugin = {
    id: "dayLine",
    afterDatasetsDraw(chart) {
      if (pointed === null) return;
      const x = chart.scales.x.getPixelForValue(pointed);
      const { top, bottom } = chart.chartArea;
      chart.ctx.save();
      chart.ctx.strokeStyle = chartMuted();
      chart.ctx.lineWidth = 1;
      chart.ctx.beginPath();
      chart.ctx.moveTo(Math.round(x) + 0.5, top);
      chart.ctx.lineTo(Math.round(x) + 0.5, bottom);
      chart.ctx.stroke();
      chart.ctx.restore();
    },
  };
  // Chart.js stacks the axes of one stack from the bottom up.
  const order = [...c.lanes].reverse();
  const datasets = order.flatMap((lane, i) =>
    lane.series.map((s) =>
      s.kind === "bar"
        ? { type: "bar" as const, label: s.name, data: s.values, yAxisID: `y${i}`, backgroundColor: s.color, stack: `lane${i}`, grouped: false, categoryPercentage: 1, barPercentage: 0.8, order: 1 }
        : {
            type: "line" as const,
            label: s.name,
            data: s.values,
            yAxisID: `y${i}`,
            borderColor: s.color,
            backgroundColor: s.color,
            borderWidth: s.dashed ? 1.5 : 2.5,
            borderDash: s.dashed ? [6, 5] : [],
            showLine: s.kind === "line",
            pointRadius: s.kind === "dots" ? 2.5 : 0,
            pointHoverRadius: s.kind === "dots" ? 3.5 : 0,
            order: 0,
          },
    ),
  );
  const scales = Object.fromEntries(
    order.map((lane, i) => [
      `y${i}`,
      {
        type: "linear" as const,
        position: "left" as const,
        stack: "lanes",
        stackWeight: lane.weight,
        offset: true,
        stacked: lane.stacked ?? false,
        beginAtZero: !lane.fromLowest,
        // Headroom for the lane's name in its corner.
        grace: "22%",
        ...(lane.max === undefined
          ? {}
          : {
              max: lane.max * 1.25,
              afterBuildTicks: (axis: { ticks: { value: number }[] }) => {
                axis.ticks = axis.ticks.filter((t) => t.value <= lane.max!);
              },
            }),
        border: { display: false },
        grid: axisColors.grid,
        ticks: { ...axisColors.ticks, maxTicksLimit: 3, callback: (value: string | number) => lane.format(Number(value)) },
        afterFit: (axis: { width: number }) => {
          // Every lane's axis as wide, so the bars line up down the chart.
          axis.width = 56;
        },
      },
    ]),
  );
  // Each lane's name in its top left corner: a turned axis title does not fit a short lane.
  const laneNames: Plugin = {
    id: "laneNames",
    afterDraw(chart) {
      const ctx = chart.ctx;
      ctx.save();
      ctx.fillStyle = chartMuted();
      ctx.font = `12px ${Chart.defaults.font.family}`;
      ctx.textBaseline = "top";
      order.forEach((lane, i) => {
        const axis = chart.scales[`y${i}`];
        if (axis) ctx.fillText(lane.name, chart.chartArea.left + 4, axis.top + 2);
      });
      ctx.restore();
    },
  };
  const chart = new Chart(canvas, {
    type: "bar",
    data: { labels: c.labels, datasets: datasets as never },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      animation: false,
      interaction: { mode: "index", intersect: false, axis: "x" },
      plugins: { legend: { display: false }, tooltip: { enabled: false } },
      onHover: (_event, elements) => {
        const index = elements[0]?.index ?? null;
        if (index === pointed) return;
        pointed = index;
        c.onPoint(index);
        chart.draw();
      },
      scales: {
        x: { ...axisColors, grid: { display: false }, border: { display: false }, ticks: { ...axisColors.ticks, maxRotation: 0, autoSkipPadding: 16 } },
        ...scales,
      } as never,
    },
    plugins: [dayLine, laneNames],
  });
  const leave = (): void => {
    pointed = null;
    c.onPoint(null);
    chart.draw();
  };
  canvas.addEventListener("mouseleave", leave);
  return {
    destroy: () => {
      canvas.removeEventListener("mouseleave", leave);
      chart.destroy();
    },
  };
}
