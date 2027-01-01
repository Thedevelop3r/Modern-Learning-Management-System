import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import ThemeRegistry from "@/theme/ThemeRegistry";
import { ToastProvider } from "@/lib/toast/ToastContext";
import NotificationsPage from "./NotificationsPage";
import * as notificationsApi from "@/lib/api/notifications";
import { ApiError } from "@/lib/api/http";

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
      roles: ["student"],
      permissions: [],
      organization: { slug: "demo", name: "Demo School" },
    },
    login: vi.fn(),
    logout: vi.fn(),
    restore: vi.fn(),
  }),
}));

function renderNotifications() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ThemeRegistry>
        <ToastProvider>
          <NotificationsPage />
        </ToastProvider>
      </ThemeRegistry>
    </QueryClientProvider>,
  );
}

describe("NotificationsPage", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders recent notifications and marks an unread item read", async () => {
    vi.spyOn(notificationsApi, "listNotificationsPage").mockResolvedValue({
      items: [
        {
          id: "notif-1",
          kind: "announcement",
          title: "Midterm schedule posted",
          body: "Check your calendar for exam rooms.",
          read: false,
          created_at: "2026-10-01T10:00:00Z",
        },
      ],
      nextCursor: null,
    });
    vi.spyOn(notificationsApi, "listNotificationPreferences").mockResolvedValue([
      { kind: "announcement", email: true, push: true },
    ]);
    const readSpy = vi
      .spyOn(notificationsApi, "markNotificationRead")
      .mockResolvedValue(undefined);

    renderNotifications();

    expect(await screen.findByText("Midterm schedule posted")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Mark read" }));

    await waitFor(() => {
      expect(readSpy).toHaveBeenCalledWith(expect.any(String), "jwt-token", "notif-1");
    });
  });

  it("renders empty state when there are no notifications", async () => {
    vi.spyOn(notificationsApi, "listNotificationsPage").mockResolvedValue({
      items: [],
      nextCursor: null,
    });
    vi.spyOn(notificationsApi, "listNotificationPreferences").mockResolvedValue([]);

    renderNotifications();

    expect(await screen.findByText("Nothing yet.")).toBeTruthy();
  });

  it("surfaces an error toast when saving a preference fails", async () => {
    vi.spyOn(notificationsApi, "listNotificationsPage").mockResolvedValue({
      items: [],
      nextCursor: null,
    });
    vi.spyOn(notificationsApi, "listNotificationPreferences").mockResolvedValue([
      { kind: "announcement", email: true, push: true },
    ]);
    vi.spyOn(notificationsApi, "setNotificationPreference").mockRejectedValue(
      new ApiError(500, "Preferences service unavailable", "Preferences service unavailable"),
    );

    renderNotifications();

    expect(await screen.findByText("Announcement")).toBeTruthy();
    const switches = screen.getAllByRole("checkbox");
    fireEvent.click(switches[0]);

    expect(await screen.findByText("Preferences service unavailable")).toBeTruthy();
  });
});
