import { expect, test } from "vitest";
import type { ReceiptIssue } from "./api";
import { issueSentence, issueWords, toSettle } from "./receiptIssues";

const issue = (over: Partial<ReceiptIssue>): ReceiptIssue => ({ code: "store", severity: "open", detail: "", ...over });

test("an issue is said in a few words, or with what does not agree", () => {
  expect(issueWords(issue({ code: "lines", count: 1 }))).toBe("1 line without a product");
  expect(issueWords(issue({ code: "date", severity: "blocking" }))).toBe("No date was read");
  expect(issueSentence(issue({ code: "date", severity: "wrong", detail: "2027-01-01 is in the future" }))).toBe("Date looks wrong: 2027-01-01 is in the future");
  expect(issueSentence(issue({ code: "website", severity: "wrong", detail: "“Ilica” is not a web address" }))).toBe("Website is wrong: “Ilica” is not a web address");
  expect(issueWords(issue({ code: "not_read", severity: "info", fields: ["tax_id", "address"] }))).toBe("Not on the reading: tax number, address");
  expect(issueWords(issue({ code: "something_new" }))).toBe("something new");
});

test("what only informs asks nothing of the user", () => {
  const all = [issue({}), issue({ code: "not_read", severity: "info" })];
  expect(toSettle(all).map((i) => i.code)).toEqual(["store"]);
  expect(toSettle(undefined)).toEqual([]);
});
