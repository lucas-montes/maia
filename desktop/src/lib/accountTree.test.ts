import { describe, expect, test } from "vitest";
import type { FinanceAccount, FinanceAccountRoot } from "./api";
import { rootsForLeaf } from "./accountTree";

function account(id: string, over: Partial<FinanceAccount> = {}): FinanceAccount {
  return {
    id,
    name: id,
    type: "cash",
    openingBalance: 0,
    note: null,
    createdAt: 0,
    source: null,
    externalId: null,
    rootId: null,
    balance: 0,
    ...over,
  };
}

function root(id: string, over: Partial<FinanceAccountRoot> = {}): FinanceAccountRoot {
  return { id, name: id, kind: "bank", source: null, ...over };
}

describe("rootsForLeaf", () => {
  test("offers a leaf with a provider number only the roots of its source", () => {
    const roots = [
      root("r-ca", { source: "credit_agricole" }),
      root("r-fr", { source: "firstrade" }),
      root("r-mine", { source: null }),
    ];
    const leaf = account("a1", { source: "credit_agricole" });
    expect(rootsForLeaf(roots, leaf).map((r) => r.id)).toEqual(["r-ca"]);
  });

  test("offers a leaf with no provider number the roots with no source", () => {
    const roots = [
      root("r-ca", { source: "credit_agricole" }),
      root("r-mine", { source: null }),
    ];
    const leaf = account("a1", { source: null });
    expect(rootsForLeaf(roots, leaf).map((r) => r.id)).toEqual(["r-mine"]);
  });
});
