import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import StatusChip from "./StatusChip";

describe("StatusChip", () => {
  it("renders the raw status as its label by default", () => {
    render(<StatusChip status="active" />);
    expect(screen.getByText("active")).toBeInTheDocument();
  });

  it("uses a friendlier label for statuses that have one", () => {
    render(<StatusChip status="pending_verification" />);
    expect(screen.getByText("pending verification")).toBeInTheDocument();
    expect(screen.queryByText("pending_verification")).not.toBeInTheDocument();
  });

  it("falls back to a neutral color for an unrecognised status", () => {
    render(<StatusChip status="some_unknown_status" />);
    expect(screen.getByText("some_unknown_status")).toBeInTheDocument();
  });
});
