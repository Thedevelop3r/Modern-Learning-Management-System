import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import ThemeRegistry from "@/theme/ThemeRegistry";
import ComposeDialog from "./ComposeDialog";
import { ApiError } from "@/lib/api/http";

function renderCompose(overrides: Partial<React.ComponentProps<typeof ComposeDialog>> = {}) {
  const onClose = vi.fn();
  const onSend = vi.fn().mockResolvedValue({ delivered: ["alice@school.edu"], failed: [] });
  const onSent = vi.fn();
  const props: React.ComponentProps<typeof ComposeDialog> = {
    initial: {
      title: "New message",
      to: [],
      subject: "",
      body: "",
    },
    onClose,
    onSend,
    onSent,
    ...overrides,
  };
  const result = render(
    <ThemeRegistry>
      <ComposeDialog {...props} />
    </ThemeRegistry>,
  );
  return { ...result, onClose, onSend, onSent };
}

describe("ComposeDialog", () => {
  it("disables Send in the empty state until a recipient is entered", () => {
    renderCompose();

    expect(screen.getByText("New message")).toBeTruthy();
    const sendButton = screen.getByRole("button", { name: "Send" }) as HTMLButtonElement;
    expect(sendButton.disabled).toBe(true);
  });

  it("submits parsed recipients, subject, and body when Send is clicked", async () => {
    const onSend = vi.fn().mockResolvedValue({ delivered: ["alice@school.edu"], failed: [] });
    const onSent = vi.fn();
    renderCompose({ onSend, onSent });

    fireEvent.change(screen.getByLabelText("To"), {
      target: { value: "alice@school.edu, bob@school.edu" },
    });
    fireEvent.change(screen.getByLabelText("Subject"), { target: { value: "Field trip" } });
    fireEvent.change(screen.getByLabelText("Message"), { target: { value: "Bus leaves at 8am." } });

    const sendButton = screen.getByRole("button", { name: "Send" });
    fireEvent.click(sendButton);

    await waitFor(() => {
      expect(onSend).toHaveBeenCalledWith(
        expect.objectContaining({
          to: ["alice@school.edu", "bob@school.edu"],
          subject: "Field trip",
          body: "Bus leaves at 8am.",
        }),
      );
      expect(onSent).toHaveBeenCalledTimes(1);
    });
  });

  it("displays an error alert when onSend rejects with ApiError", async () => {
    const onSend = vi
      .fn()
      .mockRejectedValue(new ApiError(502, "Mail relay unavailable", "Mail relay unavailable"));
    renderCompose({
      initial: {
        title: "Reply",
        to: ["alice@school.edu"],
        subject: "Re: Hello",
        body: "Thanks!",
      },
      onSend,
    });

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(await screen.findByText("Mail relay unavailable")).toBeTruthy();
  });
});
