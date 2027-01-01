import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import ThemeRegistry from "@/theme/ThemeRegistry";
import { ToastProvider } from "@/lib/toast/ToastContext";
import ChatPage from "./ChatPage";
import * as chatApi from "@/lib/api/chat";
import type { ChatMessage, Conversation } from "@/lib/api/types";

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

function renderChat() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ThemeRegistry>
        <ToastProvider>
          <ChatPage />
        </ToastProvider>
      </ThemeRegistry>
    </QueryClientProvider>,
  );
}

const sampleConversation: Conversation = {
  id: "conv-1",
  kind: "direct",
  other_user_id: "user-2",
  display_name: "Grace Hopper",
  created_by: null,
  last_message_body: "See you in class",
  last_message_at: "2026-10-01T09:00:00Z",
  unread_count: 1,
};

const sampleMessage: ChatMessage = {
  id: "msg-1",
  conversation_id: "conv-1",
  sender_user_id: "user-2",
  sender_display_name: "Grace Hopper",
  body: "See you in class",
  created_at: "2026-10-01T09:00:00Z",
};

describe("ChatPage", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders conversations and loads messages when a conversation is selected", async () => {
    vi.spyOn(chatApi, "listConversations").mockResolvedValue([sampleConversation]);
    vi.spyOn(chatApi, "listMessages").mockResolvedValue([sampleMessage]);
    vi.spyOn(chatApi, "markConversationRead").mockResolvedValue(undefined);
    const sendSpy = vi.spyOn(chatApi, "sendMessage").mockResolvedValue({
      ...sampleMessage,
      id: "msg-2",
      sender_user_id: "user-1",
      sender_display_name: "Ada Lovelace",
      body: "On my way!",
    });

    renderChat();

    const item = await screen.findByText("Grace Hopper");
    fireEvent.click(item);

    expect(await screen.findByText("See you in class")).toBeTruthy();

    const input = screen.getByPlaceholderText(/write a message/i);
    fireEvent.change(input, { target: { value: "On my way!" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => {
      expect(sendSpy).toHaveBeenCalledWith(expect.any(String), "jwt-token", "conv-1", {
        body: "On my way!",
      });
    });
  });

  it("renders empty state when there are no conversations", async () => {
    vi.spyOn(chatApi, "listConversations").mockResolvedValue([]);

    renderChat();

    expect(await screen.findByText(/no conversations yet/i)).toBeTruthy();
  });

  it("shows an error message when loading conversations fails", async () => {
    vi.spyOn(chatApi, "listConversations").mockRejectedValue(new Error("Network down"));

    renderChat();

    expect(await screen.findByText("Could not load conversations.")).toBeTruthy();
  });
});
