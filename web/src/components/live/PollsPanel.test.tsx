import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import ThemeRegistry from "@/theme/ThemeRegistry";
import { ToastProvider } from "@/lib/toast/ToastContext";
import PollsPanel from "./PollsPanel";
import * as liveCollabApi from "@/lib/api/liveCollab";
import { ApiError } from "@/lib/api/http";
import type { Poll } from "@/lib/api/types";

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

const openPoll: Poll = {
  id: "poll-1",
  session_id: "sess-1",
  question: "Ready for the quiz?",
  is_open: true,
  options: [
    { text: "Yes", votes: 3 },
    { text: "Need 5 min", votes: 1 },
  ],
  my_vote: null,
};

function renderPolls(isHost = false) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ThemeRegistry>
        <ToastProvider>
          <PollsPanel sessionId="sess-1" isHost={isHost} />
        </ToastProvider>
      </ThemeRegistry>
    </QueryClientProvider>,
  );
}

describe("PollsPanel", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders open polls and submits a vote when Vote is clicked", async () => {
    vi.spyOn(liveCollabApi, "listPolls").mockResolvedValue([openPoll]);
    const voteSpy = vi.spyOn(liveCollabApi, "votePoll").mockResolvedValue({
      ...openPoll,
      my_vote: 0,
    });

    renderPolls(false);

    expect(await screen.findByText("Ready for the quiz?")).toBeTruthy();
    const voteButtons = screen.getAllByRole("button", { name: "Vote" });
    fireEvent.click(voteButtons[0]);

    await waitFor(() => {
      expect(voteSpy).toHaveBeenCalledWith(expect.any(String), "jwt-token", "poll-1", {
        option_index: 0,
      });
    });
  });

  it("renders empty state when there are no polls", async () => {
    vi.spyOn(liveCollabApi, "listPolls").mockResolvedValue([]);

    renderPolls(false);

    expect(await screen.findByText("No polls yet.")).toBeTruthy();
  });

  it("shows an error toast when voting fails", async () => {
    vi.spyOn(liveCollabApi, "listPolls").mockResolvedValue([openPoll]);
    vi.spyOn(liveCollabApi, "votePoll").mockRejectedValue(
      new ApiError(409, "Poll is already closed", "Poll is already closed"),
    );

    renderPolls(false);

    expect(await screen.findByText("Ready for the quiz?")).toBeTruthy();
    fireEvent.click(screen.getAllByRole("button", { name: "Vote" })[0]);

    expect(await screen.findByText("Poll is already closed")).toBeTruthy();
  });
});
