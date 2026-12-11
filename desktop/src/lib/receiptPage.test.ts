import { describe, expect, test } from "vitest";
import type { ReadingAttempt, MatchingPage, ReceiptEffect } from "./api";
import { attemptSummary, beforeConfirming, betterModelOffer, deletionChoices, failedChecks, folderLeftovers, effectSentence, missingSentence, openItems, openTarget, otherReadings, readingNote, recommendationSentence, splitEffects } from "./receiptPage";

function effect(over: Partial<ReceiptEffect>): ReceiptEffect {
  return {
    id: "e1",
    receiptId: "r1",
    kind: "store_resolved",
    targetTable: "stores",
    targetId: "lidl",
    line: null,
    before: {},
    after: {},
    source: "auto",
    model: null,
    createdAt: 1,
    undoneAt: null,
    targetLabel: "lidl",
    targetLive: true,
    ...over,
  };
}

describe("effects", () => {
  test("each kind reads as what it did", () => {
    expect(effectSentence(effect({}))).toBe("Put on store lidl");
    expect(effectSentence(effect({ kind: "store_renamed", before: { name: "lidl" }, after: { name: "Lidl Hrvatska" } }))).toBe(
      "Renamed store “lidl” → “Lidl Hrvatska”",
    );
    expect(effectSentence(effect({ kind: "store_filled", after: { tax_id: "1", country: "HR" } }))).toBe(
      "Filled lidl: tax id, country",
    );
    expect(
      effectSentence(
        effect({ kind: "price_recorded", targetTable: "ingredient_prices", targetLabel: "Banana · 1.59 EUR", after: { printed: "BANANE" } }),
      ),
    ).toBe("Recorded price Banana · 1.59 EUR from “BANANE”");
  });

  test("open goes to the store, the transaction, or the ingredient of a price", () => {
    expect(openTarget(effect({}))).toEqual({ view: "stores", id: "lidl" });
    expect(openTarget(effect({ targetTable: "transactions", targetId: "t1" }))).toEqual({ view: "transactions", id: "t1" });
    expect(
      openTarget(effect({ targetTable: "ingredient_prices", targetId: "p1", after: { ingredientId: "banana" } })),
    ).toEqual({ view: "ingredients", id: "banana" });
    expect(openTarget(effect({ targetLive: false }))).toBeNull();
  });

  test("undone effects are kept apart", () => {
    const { live, undone } = splitEffects([effect({}), effect({ id: "e2", undoneAt: 5 })]);
    expect(live.map((e) => e.id)).toEqual(["e1"]);
    expect(undone.map((e) => e.id)).toEqual(["e2"]);
  });
});

describe("open items", () => {
  const page: MatchingPage = {
    receiptId: "r1",
    read: true,
    readBy: null,
    store: null,
    storeSource: null,
    recommendations: [],
    transactionId: null,
    linkSource: null,
    transactionCandidates: [],
    lines: [
      { line: 0, name: "BANANE", kind: "product", quantity: null, unit: null, price: 1, currency: "EUR", matched: null, candidates: [] },
      { line: 1, name: "BOCA", kind: "deposit", quantity: null, unit: null, price: 1, currency: "EUR", matched: null, candidates: [] },
    ],
    effects: [],
  };

  test("lists what still needs a decision, ignoring deposits", () => {
    expect(openItems(page)).toEqual(["no store", "no transaction", "1 line unmatched"]);
    expect(openItems({ ...page, read: false })).toEqual(["not read yet"]);
  });

  test("recommendations read as sentences", () => {
    expect(recommendationSentence({ kind: "rename", storeId: "lidl", current: "lidl", proposed: "Lidl Hrvatska" })).toContain(
      "“Lidl Hrvatska”",
    );
    expect(
      recommendationSentence({
        kind: "newStore",
        proposed: "Lidl FR",
        brand: "Lidl",
        country: "FR",
        taxId: "343",
        conflictsWith: { id: "lidl", name: "Lidl Hrvatska" } as never,
      }),
    ).toBe("This shop is not Lidl Hrvatska (FR, 343). Create “Lidl FR”?");
  });
});

describe("reading attempts", () => {
  const attempt: ReadingAttempt = {
    id: "a1", runId: "run", position: 0, cause: "upload", modelId: "flash", model: "gemini", outcome: "ok", error: null,
    durationMs: 4210, inputTokens: 900, outputTokens: 80, createdAt: 1, checks: [],
  };

  test("only failed checks are listed", () => {
    expect(
      failedChecks([
        { name: "lines_total", status: "failed", detail: "lines make 3.50, but the total is 4.50" },
        { name: "vat", status: "skipped", detail: "" },
        { name: "date", status: "ok", detail: "" },
      ]),
    ).toEqual(["Total: lines make 3.50, but the total is 4.50"]);
    expect(failedChecks(undefined)).toEqual([]);
  });

  test("an attempt says how it went and what it cost", () => {
    expect(attemptSummary(attempt)).toBe("read · 4.2 s · 900 in / 80 out tokens");
    expect(attemptSummary({ ...attempt, checks: [{ name: "vat", status: "failed", detail: "x" }], inputTokens: null, outputTokens: null })).toBe(
      "read, 1 check failed · 4.2 s",
    );
    expect(attemptSummary({ ...attempt, outcome: "schema_mismatch", inputTokens: null, outputTokens: null })).toBe("schema mismatch · 4.2 s");
  });
});

test("a folder import says what it leaves out", () => {
  const scan = { folder: "/r", files: [], duplicates: 0, unusable: [] as string[] };
  expect(folderLeftovers(scan)).toEqual([]);
  expect(folderLeftovers({ ...scan, duplicates: 2, unusable: ["a", "b", "c", "d"] })).toEqual([
    "2 already imported or duplicated, skipped",
    "4 too large or unreadable, skipped (a, b, c and 1 more)",
  ]);
});

test("deleting offers prices ticked, what it taught unticked, and leaves out its own links", () => {
  const choices = deletionChoices([
    effect({ id: "created", kind: "store_created" }),
    effect({ id: "on", kind: "store_resolved" }),
    effect({ id: "link", kind: "transaction_linked", targetTable: "transactions" }),
    effect({ id: "price", kind: "price_recorded", targetTable: "ingredient_prices" }),
    effect({ id: "gone", kind: "price_recorded", targetLive: false }),
    effect({ id: "undone", kind: "price_recorded", undoneAt: 5 }),
  ]);
  expect(choices.map((c) => [c.id, c.checked])).toEqual([["price", true], ["created", false]]);
});

test("confirming mentions failed checks first, then what is open", () => {
  const page = {
    read: true, store: null, recommendations: [], transactionId: "t1", lines: [],
    checks: [{ name: "date", status: "failed", detail: "2027-01-01 is in the future" }],
  } as unknown as MatchingPage;
  expect(beforeConfirming(page)).toEqual(["Date: 2027-01-01 is in the future", "no store"]);
});

describe("a reading that misses things", () => {
  const page = (over: Partial<MatchingPage>): MatchingPage => ({ completeness: null, escalation: undefined, readings: [], ...over }) as MatchingPage;
  const better = (ids: string[], mode: "auto" | "button" | "off" = "auto") => ({
    mode,
    minMissing: 3,
    models: ids.map((id) => ({ id, model: id, available: true, state: "ok" as const })),
  });
  const report = { missingKey: ["total"], missing: ["tax_id", "card_last4"], failedChecks: [], count: 2 };

  test("says what is missing, and that a better model may read more", () => {
    expect(missingSentence(page({ completeness: { report, incomplete: true }, escalation: better(["pro"]) }))).toBe(
      "Not read: total. Not on the reading: tax number, card digits. A better model may read more.",
    );
    expect(missingSentence(page({ completeness: { report, incomplete: true } }))).toBe("Not read: total. Not on the reading: tax number, card digits.");
    expect(missingSentence(page({ completeness: { report: { ...report, missingKey: [], missing: [] }, incomplete: false } }))).toBe("");
    expect(missingSentence(null)).toBe("");
  });

  test("offers a better model only when one is set up and escalation is on", () => {
    expect(betterModelOffer(page({ escalation: better(["pro"]) }))).toBe("Read with pro");
    expect(betterModelOffer(page({ escalation: better(["pro", "router"], "button") }))).toBe("Read with a better model");
    expect(betterModelOffer(page({ escalation: better(["pro"], "off") }))).toBeNull();
    expect(betterModelOffer(page({ escalation: better([]) }))).toBeNull();
  });

  test("compares when there are two readings, or one and a correction", () => {
    const ok = { outcome: "ok" } as ReadingAttempt;
    const failed = { outcome: "timeout" } as ReadingAttempt;
    expect(otherReadings(page({ readings: [ok, failed] }))).toBe(false);
    expect(otherReadings(page({ readings: [ok, ok] }))).toBe(true);
    expect(otherReadings(page({ readings: [ok], corrected: true }))).toBe(true);
  });
});

describe("what a model is doing", () => {
  test("follows the server's state", () => {
    expect(readingNote("escalating", null)).toMatch(/better model is reading it too/);
    expect(readingNote("rereading", "gemini-pro")).toBe("gemini-pro is reading it again. Both readings are kept.");
    expect(readingNote("queued", null)).toBe("Waiting for its turn to be read.");
    for (const resting of ["settled", "needs_review", "failed", "locked", null, undefined] as const) expect(readingNote(resting, null)).toBe("");
  });
});
