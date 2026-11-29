import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { PlatformAuthProvider, usePlatformAuth } from "./PlatformAuthContext";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status });
}

describe("PlatformAuthContext", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("starts anonymous with no access token", () => {
    const { result } = renderHook(() => usePlatformAuth(), { wrapper: PlatformAuthProvider });
    expect(result.current.status).toBe("anonymous");
    expect(result.current.accessToken).toBeNull();
    expect(result.current.me).toBeNull();
  });

  it("becomes authenticated on a successful login", async () => {
    const me = { id: "staff-1", display_name: "Jordan Lee", role: "admin" };
    const fetchMock = vi
      .fn()
      .mockResolvedValue(jsonResponse({ accessToken: "token-456", me }));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => usePlatformAuth(), { wrapper: PlatformAuthProvider });

    let outcome;
    await act(async () => {
      outcome = await result.current.login("jordan", "s3cret");
    });

    expect(outcome).toEqual({ kind: "signed-in", me });
    await waitFor(() => expect(result.current.status).toBe("authenticated"));
    expect(result.current.accessToken).toBe("token-456");
    expect(result.current.me).toEqual(me);

    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe("/api/platform-auth/login");
    expect(JSON.parse(init.body)).toEqual({ email: "jordan", password: "s3cret" });
  });

  it("returns the backend's own error message on a failed login", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(jsonResponse({ detail: "Invalid credentials" }, 401));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => usePlatformAuth(), { wrapper: PlatformAuthProvider });

    let outcome;
    await act(async () => {
      outcome = await result.current.login("jordan", "wrong");
    });

    expect(outcome).toEqual({ kind: "error", message: "Invalid credentials" });
    expect(result.current.status).toBe("anonymous");
  });

  it("falls back to an unreachable-backend message when fetch throws", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("network down")));

    const { result } = renderHook(() => usePlatformAuth(), { wrapper: PlatformAuthProvider });

    let outcome;
    await act(async () => {
      outcome = await result.current.login("jordan", "s3cret");
    });

    expect(outcome).toEqual({ kind: "error", message: "The platform backend is unreachable." });
  });

  it("clears state on logout", async () => {
    const me = { id: "staff-1", display_name: "Jordan Lee", role: "admin" };
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ accessToken: "token-456", me }));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => usePlatformAuth(), { wrapper: PlatformAuthProvider });
    await act(async () => {
      await result.current.login("jordan", "s3cret");
    });
    expect(result.current.status).toBe("authenticated");

    fetchMock.mockResolvedValue(jsonResponse({ ok: true }));
    await act(async () => {
      await result.current.logout();
    });

    expect(result.current.status).toBe("anonymous");
    expect(result.current.accessToken).toBeNull();
    expect(result.current.me).toBeNull();
  });
});
