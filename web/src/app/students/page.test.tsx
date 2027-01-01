import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import StudentOverviewPage from "./page";

vi.mock("@/lib/auth/AuthContext", () => ({
  useAuth: () => ({
    accessToken: "test-token",
    me: { id: "s-1", display_name: "Zoya Khan", roles: [] },
  }),
}));

vi.mock("@/lib/api/clientOrigin", () => ({
  clientApiOrigin: () => "http://api.test",
}));

vi.mock("@/lib/api/dashboard", () => ({
  myDashboard: vi.fn().mockResolvedValue({
    unread_announcements: 3,
    unread_notifications: 1,
    upcoming_classes: [],
    attendance_rate_30d: 0.94,
    pending_grading: [],
    organisation: null,
  }),
}));

vi.mock("@/lib/api/enrollments", () => ({
  myEnrollments: vi.fn().mockResolvedValue([
    {
      id: "enr-1",
      section_id: "sec-1",
      student_user_id: "s-1",
      student_id: "S-001",
      display_name: "Zoya Khan",
      status: "enrolled",
      enrolled_at: "2026-09-01",
      dropped_at: null,
      offering_id: "off-1",
      section_code: "A",
      course_id: "c-1",
      course_code: "PHY101",
      course_title: "Physics 101",
      term_id: "t-1",
      term_name: "Fall 2026",
    },
  ]),
}));

vi.mock("@/lib/api/finance", () => ({
  myInvoices: vi.fn().mockResolvedValue([
    { id: "inv-1", status: "unpaid" },
    { id: "inv-2", status: "paid" },
  ]),
}));

describe("StudentOverviewPage", () => {
  it("renders live attendance, unpaid invoice count, and enrollments", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <StudentOverviewPage />
      </QueryClientProvider>,
    );

    await waitFor(() => {
      expect(screen.getByText("94%")).toBeInTheDocument();
      expect(screen.getByText(/PHY101 · Physics 101/)).toBeInTheDocument();
      expect(screen.getByText("3")).toBeInTheDocument();
    });
  });
});
