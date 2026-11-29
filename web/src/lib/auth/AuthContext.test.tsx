import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AuthProvider, useAuth } from "./AuthContext";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status });
}

describe("AuthContext", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("starts anonymous with no access token", () => {
    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });
    expect(result.current.status).toBe("anonymous");
    expect(result.current.accessToken).toBeNull();
    expect(result.current.me).toBeNull();
  });

  it("becomes authenticated on a successful login", async () => {
    const me = { id: "user-1", display_name: "Ayesha Malik", roles: ["student"] };
    const fetchMock = vi
      .fn()
      .mockResolvedValue(jsonResponse({ accessToken: "token-123", me }));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });

    let outcome;
    await act(async () => {
      outcome = await result.current.login("ayesha", "s3cret");
    });

    expect(outcome).toEqual({ kind: "signed-in", me, accessToken: "token-123" });
    await waitFor(() => expect(result.current.status).toBe("authenticated"));
    expect(result.current.accessToken).toBe("token-123");
    expect(result.current.me).toEqual(me);

    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe("/api/auth/login");
    expect(JSON.parse(init.body)).toEqual({ login: "ayesha", password: "s3cret" });
  });

  it("surfaces a two-factor challenge without authenticating", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(jsonResponse({ twoFactor: { challenge: "abc" } }));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });

    let outcome;
    await act(async () => {
      outcome = await result.current.login("ayesha", "s3cret");
    });

    expect(outcome).toEqual({ kind: "two-factor", challenge: { challenge: "abc" } });
    expect(result.current.status).toBe("anonymous");
    expect(result.current.accessToken).toBeNull();
  });

  it("returns the backend's own error message on a failed login", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(jsonResponse({ detail: "Invalid credentials" }, 401));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });

    let outcome;
    await act(async () => {
      outcome = await result.current.login("ayesha", "wrong");
    });

    expect(outcome).toEqual({ kind: "error", message: "Invalid credentials" });
    expect(result.current.status).toBe("anonymous");
  });

  it("falls back to an unreachable-backend message when fetch throws", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("network down")));

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });

    let outcome;
    await act(async () => {
      outcome = await result.current.login("ayesha", "s3cret");
    });

    expect(outcome).toEqual({ kind: "error", message: "The backend is unreachable." });
  });

  it("restores a session from the refresh cookie", async () => {
    const me = { id: "user-1", display_name: "Ayesha Malik" };
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ accessToken: "token-456", me }));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });
    let restored;
    await act(async () => {
      restored = await result.current.restore();
    });

    expect(restored).toBe(true);
    expect(result.current.status).toBe("authenticated");
    expect(result.current.accessToken).toBe("token-456");
    expect(fetchMock).toHaveBeenCalledWith("/api/auth/refresh", { method: "POST" });
  });

  it("shares one refresh request between concurrent restores", async () => {
    const me = { id: "user-1", display_name: "Ayesha Malik" };
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ accessToken: "token-456", me }));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });
    await act(async () => {
      await Promise.all([result.current.restore(), result.current.restore()]);
    });

    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("stays anonymous when there is no session to restore", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(jsonResponse({ detail: "Not signed in." }, 401)));

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });
    let restored;
    await act(async () => {
      restored = await result.current.restore();
    });

    expect(restored).toBe(false);
    expect(result.current.status).toBe("anonymous");
    expect(result.current.accessToken).toBeNull();
  });

  it("clears state on logout", async () => {
    const me = { id: "user-1", display_name: "Ayesha Malik" };
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ accessToken: "token-123", me }));
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() => useAuth(), { wrapper: AuthProvider });
    await act(async () => {
      await result.current.login("ayesha", "s3cret");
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
