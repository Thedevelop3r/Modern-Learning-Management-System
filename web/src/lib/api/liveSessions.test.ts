import { afterEach, describe, expect, it, vi } from "vitest";
import {
  addCohost,
  admitWaiting,
  createLiveSession,
  deleteLiveSession,
  denyWaiting,
  joinLiveSession,
  listCohosts,
  listLiveSessions,
  listWaiting,
  myLiveSessions,
  removeCohost,
  updateLiveSession,
} from "./liveSessions";

const SAMPLE_BODY = {
  title: "Week 4: Loops",
  starts_at: "2026-11-03T09:00:00Z",
  ends_at: "2026-11-03T09:45:00Z",
};

describe("liveSessions api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists a section's live sessions", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listLiveSessions("http://tenant.test", "token-123", "sec-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/sections/sec-1/live-sessions");
  });

  it("creates a live session with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    await createLiveSession("http://tenant.test", "token-123", "sec-1", SAMPLE_BODY);

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/sections/sec-1/live-sessions");
    expect(init.method).toBe("POST");
  });

  it("updates a live session with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await updateLiveSession("http://tenant.test", "token-123", "session-1", SAMPLE_BODY);

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1");
    expect(init.method).toBe("PUT");
  });

  it("deletes a live session", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteLiveSession("http://tenant.test", "token-123", "session-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1");
    expect(init.method).toBe("DELETE");
  });

  it("lists my upcoming live sessions", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myLiveSessions("http://tenant.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/me/live-sessions");
  });

  it("returns a ready outcome when join responds with room details", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(
        JSON.stringify({
          room: "session-1",
          role: "host",
          token: "tok",
          expires_in: 300,
          signalling_url: "wss://live.test/v1/signal",
          ice_servers: [],
          participation_id: "part-1",
        }),
        { status: 200 },
      ),
    );
    vi.stubGlobal("fetch", fetchMock);

    const outcome = await joinLiveSession("http://tenant.test", "token-123", "session-1");

    expect(outcome.kind).toBe("ready");
    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1/join");
    expect(init.method).toBe("POST");
  });

  it("returns a pending outcome when join responds 202", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ status: "pending" }), { status: 202 }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const outcome = await joinLiveSession("http://tenant.test", "token-123", "session-1");

    expect(outcome).toEqual({ kind: "pending" });
  });

  it("lists cohosts", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listCohosts("http://tenant.test", "token-123", "session-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1/cohosts");
  });

  it("adds a cohost with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await addCohost("http://tenant.test", "token-123", "session-1", { user_id: "user-1" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1/cohosts");
    expect(init.method).toBe("POST");
  });

  it("removes a cohost", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await removeCohost("http://tenant.test", "token-123", "session-1", "user-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1/cohosts/user-1");
    expect(init.method).toBe("DELETE");
  });

  it("lists waiting participants", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listWaiting("http://tenant.test", "token-123", "session-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1/waiting");
  });

  it("admits a waiting participant", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await admitWaiting("http://tenant.test", "token-123", "session-1", "user-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1/waiting/user-1/admit");
    expect(init.method).toBe("POST");
  });

  it("denies a waiting participant", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await denyWaiting("http://tenant.test", "token-123", "session-1", "user-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/live-sessions/session-1/waiting/user-1/deny");
    expect(init.method).toBe("POST");
  });
});
