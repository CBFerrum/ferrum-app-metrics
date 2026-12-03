import { describe, expect, it } from "vitest";
import { byDomain, valueText, loadUrl, reasonOf, staleSources } from "./Home";
import { FIRST, followBody, followLine, problem } from "./Follow";
import { line } from "./Trend";

describe("metrics by domain", () => {
  it("groups by domain in name order, other last", () => {
    const g = byDomain([
      { id: "a", domain: "Sales" },
      { id: "b" },
      { id: "c", domain: "Finance" },
      { id: "d", domain: "Sales" },
    ]);
    expect(g.map(([d, l]) => [d, l.map((m) => m.id)])).toEqual([
      ["Finance", ["c"]],
      ["Sales", ["a", "d"]],
      ["Other", ["b"]],
    ]);
  });
});

describe("datasets", () => {
  it("are loaded from an address naming them and the format", () => {
    expect(loadUrl("Customers by group", "csv")).toBe("/api/app/metrics/dataset?name=Customers+by+group&format=csv");
    expect(loadUrl("a&b", "ndjson")).toBe("/api/app/metrics/dataset?name=a%26b&format=ndjson");
  });
});

describe("stale values", () => {
  it("name the sources older than they allow, each once", () => {
    expect(staleSources(undefined)).toEqual([]);
    expect(staleSources({ value: "150" })).toEqual([]);
    expect(staleSources({ value: "150", stale: [] })).toEqual([]);
    expect(staleSources({ value: "75", stale: [{ source: "returns_lake" }, { source: "orders_lake" }, { source: "orders_lake" }] })).toEqual(["orders_lake", "returns_lake"]);
  });
});

describe("no value now", () => {
  it("says why, without the name its card already shows", () => {
    expect(reasonOf("Lake revenue", new Error("Lake revenue has no value now: Metrics' engine cannot be reached"))).toBe("Metrics' engine cannot be reached");
    expect(reasonOf("Lake revenue", new Error("Lake revenue has no value for you: not yours"))).toBe("not yours");
    expect(reasonOf("Lake revenue", new Error("entity: you are not permitted to read Request"))).toBe("entity: you are not permitted to read Request");
    expect(reasonOf("Other", new Error("Lake revenue has no value now: x"))).toBe("Lake revenue has no value now: x");
    expect(reasonOf("Lake revenue", "offline")).toBe("offline");
  });
});

describe("a metric's value", () => {
  it("reads a currency unit as money, other units as a grouped number then the unit", () => {
    expect(valueText("1808840.88", "INR", "en-IN")).toBe("₹18,08,840.88");
    expect(valueText("16", "invoices", "en-US")).toBe("16 invoices");
    expect(valueText("1234567.5", "%", "en-US")).toBe("1,234,567.5 %");
    expect(valueText("n/a", "", "en-US")).toBe("n/a");
  });
});

describe("following a metric", () => {
  it("a digest has a frequency and no limit, an alert a condition, a limit and its minutes", () => {
    expect(followBody("m1", FIRST)).toEqual({ metric: "m1", kind: "Digest", frequency: "Weekly" });
    expect(followBody("m1", { ...FIRST, kind: "Alert", limit: " 10.5 ", every: "30", condition: "Below" })).toEqual({
      metric: "m1",
      kind: "Alert",
      condition: "Below",
      limit_value: "10.5",
      check_every_minutes: 30,
    });
  });

  it("an alert needs a number for its limit and 15 to 1,440 minutes", () => {
    const alert = { ...FIRST, kind: "Alert" as const, limit: "5" };
    expect(problem(FIRST)).toBeNull();
    expect(problem(alert)).toBeNull();
    expect(problem({ ...alert, limit: "" })).toMatch(/limit/);
    expect(problem({ ...alert, limit: "ten" })).toMatch(/limit/);
    expect(problem({ ...alert, limit: "-2.5" })).toBeNull();
    expect(problem({ ...alert, every: "14" })).toMatch(/15/);
    expect(problem({ ...alert, every: "1441" })).toMatch(/15/);
    expect(problem({ ...alert, every: "soon" })).toMatch(/15/);
  });

  it("a follow says where it stands and why it is not read", () => {
    expect(followLine({ id: "a", kind: "Digest" })).toBe("Delivered as often as you ask");
    expect(followLine({ id: "a", kind: "Alert", condition: "Above", limit_value: "10", state: "Crossed" })).toBe("above 10: crossed");
    expect(followLine({ id: "a", kind: "Alert", condition: "Below", limit_value: "10" })).toBe("below 10: not checked yet");
    expect(followLine({ id: "a", kind: "Alert", condition: "Above", limit_value: "10", state: "Inside", last_error: "no value now" })).toContain("not read last time: no value now");
    expect(followLine({ id: "a", kind: "Alert", active: false, last_error: "you may no longer open the card" })).toBe("Stopped: you may no longer open the card");
  });
});

describe("a metric by month", () => {
  it("draws each value by its place and leaves a gap for a month with none", () => {
    const pts = line(
      [
        { start: "2026-09-01", value: "10", partial: false },
        { start: "2026-10-01", value: null, partial: false },
        { start: "2026-11-01", value: "30", partial: true },
      ],
      100,
      50,
    );
    expect(pts.map((p) => [p.x, p.y])).toEqual([[0, 50], [100, 0]]);
    expect(line([], 100, 50)).toEqual([]);
    expect(line([{ start: "2026-11-01", value: "5", partial: true }], 100, 50).map((p) => p.x)).toEqual([50]);
  });
});
