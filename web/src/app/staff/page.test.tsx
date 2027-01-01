import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import StaffOverviewPage from "./page";

vi.mock("@/lib/auth/AuthContext", () => ({
  useAuth: () => ({
    accessToken: "test-token",
    me: { id: "t-1", display_name: "Mr. Siddiqui", roles: ["teacher"] },
  }),
}));

vi.mock("@/lib/api/clientOrigin", () => ({
  clientApiOrigin: () => "http://api.test",
}));

vi.mock("@/lib/api/dashboard", () => ({
  myDashboard: vi.fn().mockResolvedValue({
    unread_announcements: 2,
    unread_notifications: 5,
    upcoming_classes: [
      {
        section_id: "sec-1",
        section_code: "A",
        course_code: "PHY101",
        course_title: "Physics 101",
        next_date: "2026-10-05",
        starts_at: "09:00:00",
        ends_at: "10:00:00",
        location: "Room 204",
      },
    ],
    attendance_rate_30d: null,
    pending_grading: [
      {
        assignment_id: "asg-1",
        title: "Lab Report 1",
        section_code: "A",
        course_code: "PHY101",
        pending: 7,
      },
    ],
    organisation: null,
  }),
}));

describe("StaffOverviewPage", () => {
  it("renders live upcoming classes and pending grading counts", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <StaffOverviewPage />
      </QueryClientProvider>,
    );

    await waitFor(() => {
      expect(screen.getByText(/PHY101 · Physics 101/)).toBeInTheDocument();
      expect(screen.getByText("Lab Report 1")).toBeInTheDocument();
      expect(screen.getByText("7 pending")).toBeInTheDocument();
    });
  });
});
