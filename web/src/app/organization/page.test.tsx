import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import OrganizationOverviewPage from "./page";

vi.mock("@/lib/auth/AuthContext", () => ({
  useAuth: () => ({
    accessToken: "test-token",
    me: { id: "u-1", display_name: "Admin User", roles: ["org_admin"] },
  }),
}));

vi.mock("@/lib/api/clientOrigin", () => ({
  clientApiOrigin: () => "http://api.test",
  currentTenantSlug: () => "hps",
}));

vi.mock("@/lib/api/dashboard", () => ({
  myDashboard: vi.fn().mockResolvedValue({
    unread_announcements: 1,
    unread_notifications: 4,
    upcoming_classes: [],
    attendance_rate_30d: null,
    pending_grading: [],
    organisation: { active_students: 120, active_staff: 15, sections: 8 },
  }),
}));

vi.mock("@/lib/api/students", () => ({
  listStudentsPage: vi.fn().mockResolvedValue({
    items: [
      {
        user_id: "s-1",
        student_id: "S-001",
        display_name: "Zoya Khan",
        email: "zoya@hps.test",
        status: "active",
      },
    ],
    total: 120,
  }),
}));

describe("OrganizationOverviewPage", () => {
  it("renders live dashboard metrics and recent students", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <OrganizationOverviewPage />
      </QueryClientProvider>,
    );

    await waitFor(() => {
      expect(screen.getByText("120")).toBeInTheDocument();
      expect(screen.getByText("15")).toBeInTheDocument();
      expect(screen.getByText("Zoya Khan")).toBeInTheDocument();
    });
  });
});
