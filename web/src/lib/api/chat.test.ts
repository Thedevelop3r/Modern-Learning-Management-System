import { afterEach, describe, expect, it, vi } from "vitest";
import {
  addChatParticipant,
  listChatParticipants,
  listConversations,
  listMessages,
  markConversationRead,
  removeChatParticipant,
  sendMessage,
  startConversation,
} from "./chat";

describe("chat api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists the caller's conversations", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listConversations("http://tenant.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/me/conversations");
  });

  it("starts a conversation with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await startConversation("http://tenant.test", "token-123", { recipient_user_id: "user-1" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/me/conversations");
    expect(init.method).toBe("POST");
  });

  it("lists a conversation's messages", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listMessages("http://tenant.test", "token-123", "conv-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/conversations/conv-1/messages");
  });

  it("sends a message with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await sendMessage("http://tenant.test", "token-123", "conv-1", { body: "hi" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/conversations/conv-1/messages");
    expect(init.method).toBe("POST");
  });

  it("marks a conversation read with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await markConversationRead("http://tenant.test", "token-123", "conv-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/conversations/conv-1/read");
    expect(init.method).toBe("PUT");
  });

  it("lists a conversation's participants", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listChatParticipants("http://tenant.test", "token-123", "conv-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/conversations/conv-1/participants");
  });

  it("adds a participant with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    await addChatParticipant("http://tenant.test", "token-123", "conv-1", { user_id: "user-2" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/conversations/conv-1/participants");
    expect(init.method).toBe("POST");
  });

  it("removes a participant", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await removeChatParticipant("http://tenant.test", "token-123", "conv-1", "user-2");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/conversations/conv-1/participants/user-2");
    expect(init.method).toBe("DELETE");
  });
});
