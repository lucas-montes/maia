import { expect, it, vi } from "vitest";
import { NAV, NAV_BOTTOM } from "./nav";

it("has every page exactly once", async () => {
  // Some views read their last choice as they load.
  vi.stubGlobal("localStorage", { getItem: () => null });
  const { routes } = await import("../views");
  const listed = [...NAV.flatMap((g) => g.pages), ...NAV_BOTTOM].map((p) => p.view);
  expect([...listed].sort()).toEqual(Object.keys(routes).sort());
});
