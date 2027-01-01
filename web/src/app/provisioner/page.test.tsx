import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import ProvisionerOverviewPage from "./page";

vi.mock("@/lib/auth/PlatformAuthContext", () => ({
  usePlatformAuth: () => ({
    accessToken: "platform-token",
    me: { id: "p-1", display_name: "Operator", email: "op@modernlms.test" },
  }),
}));

vi.mock("@/lib/platformApi", () => ({
  platformApiOrigin: () => "http://platform.test",
}));

vi.mock("@/lib/api/platformOrganizations", () => ({
  listOrganizations: vi.fn().mockResolvedValue([
    {
      id: "org-1",
      slug: "hps",
      name: "High Physics School",
      kind: "school",
      country_code: "PK",
      status: "active",
      region: "eu-west-1",
      created_at: "2026-09-01T00:00:00Z",
    },
    {
      id: "org-2",
      slug: "nova",
      name: "Nova Academy",
      kind: "school",
      country_code: "US",
      status: "pending_verification",
      region: "us-east-1",
      created_at: "2026-09-02T00:00:00Z",
    },
  ]),
}));

describe("ProvisionerOverviewPage", () => {
  it("renders live tenant counts and recent organizations", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <ProvisionerOverviewPage />
      </QueryClientProvider>,
    );

    await waitFor(() => {
      expect(screen.getByText("High Physics School")).toBeInTheDocument();
      expect(screen.getByText("Nova Academy")).toBeInTheDocument();
    });
  });
});
