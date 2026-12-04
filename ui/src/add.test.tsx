// @vitest-environment jsdom
// "Add to a dashboard" driven in a page: one press posts the record action once and says where the tile is; the server's
// refusal (not theirs to change, a shipped dashboard, a full one) is shown inside the dialog, which stays open.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const toasted = vi.hoisted(() => [] as { message: string; tone?: string; action?: { label: string } }[]);
vi.mock("@ferrum/kit", async (original) => ({
  ...(await original<typeof import("@ferrum/kit")>()),
  toast: (message: string, tone?: string, opts?: { action?: { label: string } }) => void toasted.push({ message, tone, action: opts?.action }),
}));

import { AddToDashboard, dashboardPath } from "./AddToDashboard";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const sent: { url: string; body: unknown }[] = [];
let answer: () => Response;
let release: () => void = () => {};

beforeEach(() => {
  sent.length = 0;
  toasted.length = 0;
  document.body.innerHTML = "";
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
    this.removeAttribute("open");
  };
  answer = () => new Response(JSON.stringify({ added: true, dashboard: "d1", item: "metric-0000abcd-number" }), { status: 200, headers: { "content-type": "application/json" } });
  vi.stubGlobal("fetch", async (url: string, init: { method?: string; body?: string } = {}) => {
    if (init.method === "POST") {
      sent.push({ url: String(url), body: init.body ? JSON.parse(init.body) : null });
      // The answer waits until the test lets it go, so a second press lands while the first is under way.
      await new Promise<void>((r) => (release = r));
      return answer();
    }
    return new Response(JSON.stringify({ rows: [{ id: "d1", label: "Mine" }], total: 1 }), { status: 200, headers: { "content-type": "application/json" } });
  });
});
afterEach(() => vi.unstubAllGlobals());

async function mount(onClose: () => void) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const host = document.createElement("div");
  document.body.append(host);
  await act(async () => {
    createRoot(host).render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <AddToDashboard metric="m1" name="Customers" start="d1" onClose={onClose} />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  });
}
const text = () => (document.body.textContent ?? "").replace(/\s+/g, " ");
const add = () => [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Add") as HTMLButtonElement;
const press = async () => void (await act(async () => add().click()));
const answered = async () => void (await act(async () => release()));

describe("adding a metric to a dashboard", () => {
  it("adding a metric posts once and says where it is", async () => {
    const closed = vi.fn();
    await mount(closed);
    expect(text()).toContain("Add Customers to a dashboard");
    await press();
    await press();
    await answered();
    expect(sent).toHaveLength(1);
    expect(sent[0].url).toMatch(/\/Metric\/m1\/actions\/add_to_dashboard$/);
    expect(sent[0].body).toEqual({ dashboard: "d1", view: "number" });
    expect(toasted).toEqual([{ message: "Added to the dashboard", tone: "success", action: expect.objectContaining({ label: "Open it" }) }]);
    expect(dashboardPath("d1")).toBe("/studio/dashboards/d1");
    expect(closed).toHaveBeenCalled();
  });

  it("a refusal is shown in the dialog", async () => {
    answer = () => new Response(JSON.stringify({ message: "a dashboard an app ships is not changed: copy it, then add to the copy" }), { status: 422, headers: { "content-type": "application/json" } });
    const closed = vi.fn();
    await mount(closed);
    await press();
    await answered();
    expect(text()).toContain("copy it, then add to the copy");
    expect(toasted).toHaveLength(0);
    expect(closed).not.toHaveBeenCalled();
  });
});
