import { describe, expect, it } from "vitest";
import { byGroup, sizeText } from "./backups";

describe("byGroup", () => {
  it("puts tables under the phone's groups, in its order, unknown ones last", () => {
    const groups = byGroup({ tags: 3, tasks: 2, task_tags: 1, mystery: 4, body_metrics: 0 });
    expect(groups.map((g) => [g.group, g.rows])).toEqual([
      ["Tasks", 3],
      ["Body", 0],
      ["Tags", 3],
      ["Other", 4],
    ]);
    expect(groups[0].tables).toEqual([
      ["tasks", 2],
      ["task_tags", 1],
    ]);
  });
  it("is empty for an empty backup", () => expect(byGroup({})).toEqual([]));
});

describe("sizeText", () => {
  it.each([
    [512, "512 B"],
    [113_325, "111 KB"],
    [1_468_006, "1.4 MB"],
  ])("%i bytes is %s", (bytes, text) => expect(sizeText(bytes)).toBe(text));
});
