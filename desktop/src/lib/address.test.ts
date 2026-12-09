import { describe, expect, it } from "vitest";
import { formatAddress, parseAddress } from "./address";

const views = ["dashboard", "ingredients"];

describe("addresses", () => {
  it("name a page, or an item on it", () => {
    expect(parseAddress("#/ingredients", views)).toEqual({ view: "ingredients", item: null });
    expect(parseAddress("#/ingredients/", views)).toEqual({ view: "ingredients", item: null });
    expect(parseAddress("#/ingredients/0198-a", views)).toEqual({ view: "ingredients", item: "0198-a" });
  });

  it("carry any id", () => {
    for (const item of ["a/b", "50% off", "ünï", "a b#c", "new"]) {
      expect(parseAddress(formatAddress({ view: "ingredients", item }), views)).toEqual({ view: "ingredients", item });
    }
  });

  it("are null for a page that does not exist", () => {
    for (const hash of ["", "#", "#/", "#/todos", "#/todos/1"]) expect(parseAddress(hash, views)).toBeNull();
  });

  it("open the page when the id is unreadable", () => {
    expect(parseAddress("#/ingredients/%E0%A4%A", views)).toEqual({ view: "ingredients", item: null });
  });
});
