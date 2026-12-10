/* Rows ticked in a list, to act on many at once. The ticks are row ids: they hold
   across pages, stages and searches until the action is done or they are cleared. */

/** Ticks or unticks one row. With `range`, every row from the last one ticked or
 *  unticked to this one, in the list's order, follows it. Returns the new anchor. */
export function tick(selected: Set<string>, order: string[], id: string, on: boolean, anchor: string | null, range: boolean): string {
  const from = anchor === null ? -1 : order.indexOf(anchor);
  const to = order.indexOf(id);
  const ids = range && from >= 0 && to >= 0 ? order.slice(Math.min(from, to), Math.max(from, to) + 1) : [id];
  for (const each of ids) {
    if (on) selected.add(each);
    else selected.delete(each);
  }
  return id;
}

/** Drops the ticks of rows that are gone or can no longer be acted on. */
export function prune(selected: Set<string>, can: Set<string>): void {
  for (const id of [...selected]) if (!can.has(id)) selected.delete(id);
}

/** The box above the column: ticked when every given row is, half when some are. */
export function headState(selected: Set<string>, ids: string[]): "all" | "some" | "none" {
  const n = ids.filter((id) => selected.has(id)).length;
  return n === 0 ? "none" : n === ids.length ? "all" : "some";
}
