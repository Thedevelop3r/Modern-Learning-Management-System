import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import StatTile from "./StatTile";

describe("StatTile", () => {
  it("renders the label and value", () => {
    render(<StatTile label="Active students" value="1,204" />);
    expect(screen.getByText("Active students")).toBeInTheDocument();
    expect(screen.getByText("1,204")).toBeInTheDocument();
  });

  it("renders no delta or sparkline when neither is given", () => {
    const { container } = render(<StatTile label="Active students" value="1,204" />);
    expect(screen.queryByText("vs last period")).not.toBeInTheDocument();
    expect(container.querySelector("svg")).not.toBeInTheDocument();
  });

  it("shows the delta value and comparison caption when a delta is given", () => {
    render(
      <StatTile
        label="Active students"
        value="1,204"
        delta={{ value: "+4%", direction: "up", goodDirection: "up" }}
      />,
    );
    expect(screen.getByText("+4%")).toBeInTheDocument();
    expect(screen.getByText("vs last period")).toBeInTheDocument();
  });

  it("renders a sparkline when given two or more trend points", () => {
    const { container } = render(
      <StatTile label="Active students" value="1,204" trend={[10, 12, 9, 15]} />,
    );
    expect(container.querySelector("svg")).toBeInTheDocument();
  });

  it("does not render a sparkline for a single trend point", () => {
    const { container } = render(<StatTile label="Active students" value="1,204" trend={[10]} />);
    expect(container.querySelector("svg")).not.toBeInTheDocument();
  });
});
