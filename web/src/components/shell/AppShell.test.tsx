import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AuthProvider } from "@/lib/auth/AuthContext";
import { PlatformAuthProvider } from "@/lib/auth/PlatformAuthContext";
import AppShell from "./AppShell";

const replaceMock = vi.fn();
const pushMock = vi.fn();
let currentPathname = "/organization/students";

vi.mock("next/navigation", () => ({
  usePathname: () => currentPathname,
  useRouter: () => ({ replace: replaceMock, push: pushMock }),
}));

vi.mock("./Sidebar", () => ({
  default: () => <nav data-testid="sidebar" />,
}));

vi.mock("./Topbar", () => ({
  default: () => <header data-testid="topbar" />,
}));

vi.mock("@/components/ui/AuroraBackground", () => ({
  default: () => null,
}));

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status });
}

describe("AppShell session restore", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    replaceMock.mockReset();
    pushMock.mockReset();
    currentPathname = "/organization/students";
  });

  it("restores tenant session once and renders children when refresh succeeds", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      jsonResponse({
        accessToken: "token-restored",
        me: { id: "u-1", display_name: "Amina", roles: ["org_admin"] },
      }),
    );
    vi.stubGlobal("fetch", fetchMock);

    render(
      <PlatformAuthProvider>
        <AuthProvider>
          <AppShell personaKey="organization" title="Students">
            <div data-testid="page-body">Student list</div>
          </AppShell>
        </AuthProvider>
      </PlatformAuthProvider>,
    );

    await waitFor(() => {
      expect(screen.getByTestId("page-body")).toHaveTextContent("Student list");
    });

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock).toHaveBeenCalledWith("/api/auth/refresh", { method: "POST" });
    expect(replaceMock).not.toHaveBeenCalled();
  });

  it("redirects to sign-in with ?next= when refresh fails", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(jsonResponse({ detail: "Expired refresh token" }, 401));
    vi.stubGlobal("fetch", fetchMock);

    render(
      <PlatformAuthProvider>
        <AuthProvider>
          <AppShell personaKey="organization" title="Students">
            <div data-testid="page-body">Student list</div>
          </AppShell>
        </AuthProvider>
      </PlatformAuthProvider>,
    );

    await waitFor(() => {
      expect(replaceMock).toHaveBeenCalledWith(
        "/?next=%2Forganization%2Fstudents",
      );
    });
    expect(screen.queryByTestId("page-body")).toBeNull();
  });

  it("restores platform session for provisioner persona", async () => {
    currentPathname = "/provisioner/organizations";
    const fetchMock = vi.fn().mockResolvedValue(
      jsonResponse({
        accessToken: "platform-token",
        me: { id: "p-1", display_name: "Operator", email: "op@example.com" },
      }),
    );
    vi.stubGlobal("fetch", fetchMock);

    render(
      <PlatformAuthProvider>
        <AuthProvider>
          <AppShell personaKey="provisioner" title="Provisioner console">
            <div data-testid="provisioner-body">Organisations</div>
          </AppShell>
        </AuthProvider>
      </PlatformAuthProvider>,
    );

    await waitFor(() => {
      expect(screen.getByTestId("provisioner-body")).toHaveTextContent("Organisations");
    });

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock).toHaveBeenCalledWith("/api/platform-auth/refresh", { method: "POST" });
  });
});
