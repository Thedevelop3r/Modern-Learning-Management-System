import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import ThemeRegistry from "@/theme/ThemeRegistry";
import { ToastProvider } from "@/lib/toast/ToastContext";
import Sidebar from "@/components/shell/Sidebar";
import Topbar from "@/components/shell/Topbar";
import { personas } from "@/lib/personas";

vi.mock("next/navigation", () => ({
  usePathname: () => "/staff",
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
}));

vi.mock("@/lib/auth/AuthContext", () => ({
  useAuth: () => ({
    status: "authenticated",
    accessToken: "tok",
    me: {
      id: "u-1",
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

function renderWithProviders(ui: React.ReactElement) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ThemeRegistry>
        <ToastProvider>{ui}</ToastProvider>
      </ThemeRegistry>
    </QueryClientProvider>,
  );
}

describe("Portal shell accessibility", () => {
  it("renders a labeled navigation landmark with aria-current on the active link", () => {
    renderWithProviders(<Sidebar persona={personas.staff} />);
    const nav = screen.getByRole("navigation", { name: "Staff navigation" });
    expect(nav).toBeTruthy();
    const activeLink = screen.getByRole("link", { current: "page" });
    expect(activeLink.getAttribute("href")).toBe("/staff");
  });

  it("renders a banner landmark with a top-level h1 and labeled icon buttons", () => {
    renderWithProviders(<Topbar persona={personas.staff} title="Staff workspace" />);
    expect(screen.getByRole("banner")).toBeTruthy();
    expect(screen.getByRole("heading", { level: 1, name: "Staff workspace" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Notifications" })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Switch to (light|dark) mode/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Profile photo" })).toBeTruthy();
  });
});
