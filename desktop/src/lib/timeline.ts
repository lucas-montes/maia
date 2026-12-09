/* Where the day's timed tasks go on the Overview's timeline. */

export interface Timed {
  startTimeMinutes: number | null;
  endTimeMinutes: number | null;
}

export interface Placed<T> {
  task: T;
  /** Minutes from midnight; the end is made up when the task has none. */
  start: number;
  end: number;
  /** Side by side when they overlap: which column, of how many. */
  lane: number;
  lanes: number;
}

/** So short a task can still be read and clicked. */
const SHORTEST = 30;
const DAY = 24 * 60;

export function place<T extends Timed>(tasks: T[]): Placed<T>[] {
  const timed = tasks
    .flatMap((task) => {
      if (task.startTimeMinutes === null) return [];
      const start = Math.min(task.startTimeMinutes, DAY - SHORTEST);
      // One that ends "before" it starts runs past midnight.
      const given = task.endTimeMinutes ?? start;
      const end = given < start ? DAY : Math.max(given, start + SHORTEST);
      return [{ task, start, end, lane: 0, lanes: 1 }];
    })
    .sort((a, b) => a.start - b.start || b.end - a.end);

  // A group is a run of tasks that overlap, directly or through one another.
  let group: Placed<T>[] = [];
  let groupEnd = -1;
  const close = (): void => {
    const lanes = Math.max(0, ...group.map((p) => p.lane + 1));
    for (const p of group) p.lanes = lanes;
  };
  for (const p of timed) {
    if (p.start >= groupEnd) {
      close();
      group = [];
      groupEnd = -1;
    }
    const taken = new Set(group.filter((o) => o.end > p.start).map((o) => o.lane));
    while (taken.has(p.lane)) p.lane += 1;
    group.push(p);
    groupEnd = Math.max(groupEnd, p.end);
  }
  close();
  return timed;
}

/** The hours to draw: 8 to 21, and more when the day or the clock needs it. */
export function hoursShown(placed: { start: number; end: number }[], now: number): { from: number; to: number } {
  const from = Math.min(8, Math.floor(now / 60), ...placed.map((p) => Math.floor(p.start / 60)));
  const to = Math.max(21, Math.ceil((now + 1) / 60), ...placed.map((p) => Math.ceil(p.end / 60)));
  return { from, to };
}
