import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import ThemeRegistry from "@/theme/ThemeRegistry";
import { ToastProvider } from "@/lib/toast/ToastContext";
import MyLeaveRequests from "./MyLeaveRequests";
import * as leaveApi from "@/lib/api/leaveRequests";

vi.mock("@/lib/auth/AuthContext", () => ({
  useAuth: () => ({
    status: "authenticated",
    accessToken: "jwt-token",
    me: {
      id: "user-1",
      display_name: "Ada Lovelace",
      email: "ada@school.edu",
      username: "ada",
      must_change_password: false,
      two_factor_enabled: false,
      two_factor_required: false,
      roles: ["teacher"],
      permissions: [],
      organization: { slug: "demo", name: "Demo School" },
    },
    login: vi.fn(),
    logout: vi.fn(),
    restore: vi.fn(),
  }),
}));

function renderLeaveRequests() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ThemeRegistry>
        <ToastProvider>
          <MyLeaveRequests />
        </ToastProvider>
      </ThemeRegistry>
    </QueryClientProvider>,
  );
}

describe("MyLeaveRequests", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders existing leave requests and submits a new request via the dialog", async () => {
    vi.spyOn(leaveApi, "myLeaveRequests").mockResolvedValue([
      {
        id: "lr-1",
        requester_user_id: "user-1",
        requester_name: "Ada Lovelace",
        campus_id: null,
        department_id: null,
        starts_on: "2026-11-01",
        ends_on: "2026-11-03",
        reason: "Medical appointment",
        state: "approved",
        reviewed_by: "admin-1",
        reviewed_at: "2026-10-21T08:00:00Z",
        review_note: "Approved",
        created_at: "2026-10-20T08:00:00Z",
      },
    ]);
    const createSpy = vi.spyOn(leaveApi, "createLeaveRequest").mockResolvedValue({
      id: "lr-2",
      requester_user_id: "user-1",
      requester_name: "Ada Lovelace",
      campus_id: null,
      department_id: null,
      starts_on: "2026-12-01",
      ends_on: "2026-12-02",
      reason: "Family travel",
      state: "pending",
      reviewed_by: null,
      reviewed_at: null,
      review_note: null,
      created_at: "2026-11-20T08:00:00Z",
    });

    renderLeaveRequests();

    expect(await screen.findByText("Medical appointment")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Request leave" }));
    fireEvent.change(screen.getByLabelText("Starts on"), { target: { value: "2026-12-01" } });
    fireEvent.change(screen.getByLabelText("Ends on"), { target: { value: "2026-12-02" } });
    fireEvent.change(screen.getByLabelText("Reason"), { target: { value: "Family travel" } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(createSpy).toHaveBeenCalledWith(expect.any(String), "jwt-token", {
        starts_on: "2026-12-01",
        ends_on: "2026-12-02",
        reason: "Family travel",
      });
    });
  });

  it("renders empty state when there are no leave requests", async () => {
    vi.spyOn(leaveApi, "myLeaveRequests").mockResolvedValue([]);

    renderLeaveRequests();

    expect(await screen.findByText("No leave requests yet.")).toBeTruthy();
  });

  it("renders error state when fetching leave requests fails", async () => {
    vi.spyOn(leaveApi, "myLeaveRequests").mockRejectedValue(new Error("Service unavailable"));

    renderLeaveRequests();

    expect(await screen.findByText("Service unavailable")).toBeTruthy();
  });
});
