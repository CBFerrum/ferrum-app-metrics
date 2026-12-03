// "See the records": shown for a metric whose value names one list of records, opening that list; never for a composed one.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { DrillButton, DrillDialog } from "./Drill";

const draw = (node: ReactNode) =>
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter>{node}</MemoryRouter>
    </QueryClientProvider>,
  );

const won = { entity: "Customer", filters: [["customer_type", "=", "Company"]] };

describe("the records a metric counts", () => {
  it("a query metric offers its records", () => {
    expect(draw(<DrillButton drill={won} onOpen={() => {}} />)).toContain("See the records");
    const html = draw(<DrillDialog name="Companies" drill={won} onClose={() => {}} />);
    expect(html).toContain("What Companies counts");
    expect(html).toContain('data-entity="Customer"');
  });

  it("a composed metric offers none", () => {
    expect(draw(<DrillButton drill={null} onOpen={() => {}} />)).not.toContain("See the records");
    expect(draw(<DrillButton drill={undefined} onOpen={() => {}} />)).toBe("");
  });
});
