// The follow dialog as it is drawn: a digest asks how often, an alert asks which side of what limit and how often to check.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FollowDialog } from "./Follow";

const draw = (start: "Digest" | "Alert") =>
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <FollowDialog metric="m1" name="Customers" start={start} onClose={() => {}} />
    </QueryClientProvider>,
  );

describe("the follow dialog", () => {
  it("a digest asks how often and nothing about a limit", () => {
    const html = draw("Digest");
    expect(html).toContain("Follow Customers");
    expect(html).toContain("follow-frequency");
    expect(html).not.toContain("follow-limit");
  });

  it("an alert asks above or below, a limit and the minutes between checks, and its button sets the alert", () => {
    const html = draw("Alert");
    expect(html).toContain("Alert me about Customers");
    for (const id of ["follow-condition", "follow-limit", "follow-every"]) expect(html).toContain(id);
    expect(html).not.toContain("follow-frequency");
    expect(html).toContain("Set the alert");
    // Nothing is typed yet: the button waits for a limit.
    expect(html).toMatch(/<button[^>]*disabled[^>]*>[^<]*(<[^>]+>)*[^<]*Set the alert/);
  });
});
