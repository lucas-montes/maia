import { describe, expect, it } from "vitest";
import type { MailAccount, SyncInfo } from "./api";
import { pairingPayload, pairingProblem } from "./pairing";
import { sources, when } from "./syncText";

const NOW = new Date(2026, 11, 9, 14, 20).getTime();
const at = (month: number, day: number, hour: number, year = 2026): number => new Date(year, month - 1, day, hour, 5).getTime();

const account = (more: Partial<MailAccount>): MailAccount => ({ id: "a", provider: "google", address: "a@x.com", status: "connected", lastSyncAt: null, lastError: null, ...more });
const info = (more: Partial<SyncInfo> = {}): SyncInfo => ({
  port: 3030,
  localUrl: "http://127.0.0.1:3030",
  lanUrl: "http://192.0.2.10:3030",
  lanIp: "192.0.2.10",
  apiKey: "k",
  isListening: true,
  trading212On: false,
  times: { phone: null, trading212: { lastAt: null, error: null }, mail: [] },
  ...more,
});

describe("when", () => {
  it("counts days from local midnight", () => {
    expect(when(at(12, 9, 0), NOW)).toMatch(/^Today at /);
    expect(when(at(12, 8, 23), NOW)).toMatch(/^Yesterday at /);
    expect(when(at(12, 7, 23), NOW)).not.toMatch(/day at /);
  });
  it("names the year only when it is another one", () => {
    expect(when(at(1, 2, 9), NOW)).not.toContain("2026");
    expect(when(at(12, 30, 9, 2025), NOW)).toContain("2025");
  });
});

describe("sources", () => {
  it("always has the phone, and Trading 212 only when it is on", () => {
    expect(sources(info(), NOW).map((s) => [s.name, s.words])).toEqual([["Phone", "Not synced yet"]]);
    expect(sources(info({ trading212On: true }), NOW).map((s) => s.name)).toEqual(["Phone", "Trading 212"]);
  });
  it("says what went wrong instead of an old time", () => {
    const times = {
      phone: at(12, 9, 14),
      trading212: { lastAt: at(12, 9, 13), error: "401" },
      mail: [account({ status: "reconnect", lastSyncAt: at(12, 9, 9) }), account({ id: "b", provider: "microsoft", lastError: "timeout", lastSyncAt: at(12, 9, 9) })],
    };
    expect(sources(info({ trading212On: true, times }), NOW).map((s) => [s.name, s.state])).toEqual([
      ["Phone", null],
      ["Trading 212", "failed"],
      ["Google", "waiting"],
      ["Outlook", "failed"],
    ]);
  });
  it("tells two accounts of one service apart by address", () => {
    const mail = [account({}), account({ id: "b", address: "b@x.com" })];
    expect(sources(info({ times: { ...info().times!, mail } }), NOW).slice(1).map((s) => [s.name, s.words])).toEqual([["a@x.com", "Connected"], ["b@x.com", "Connected"]]);
  });
  it("is empty when the database could not be read", () => expect(sources(info({ times: null }), NOW)).toEqual([]));
});

describe("pairing", () => {
  it("holds what the phone reads", () => expect(JSON.parse(pairingPayload(info()))).toEqual({ url: "http://192.0.2.10:3030", apiKey: "k", version: 1 }));
  it("says when a phone could not use it", () => {
    expect(pairingProblem(info())).toBeNull();
    expect(pairingProblem(info({ apiKey: "" }))).toContain("no API key");
    expect(pairingProblem(info({ lanIp: "127.0.0.1" }))).toContain("not on a network");
  });
});
