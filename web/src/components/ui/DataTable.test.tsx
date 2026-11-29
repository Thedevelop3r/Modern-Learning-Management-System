import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import DataTable from "./DataTable";

type Row = { id: string; name: string };

const columns = [
  { key: "name", header: "Name", render: (row: Row) => row.name },
];

describe("DataTable", () => {
  it("shows a spinner while loading", () => {
    render(<DataTable<Row> columns={columns} rows={undefined} rowKey={(r) => r.id} isLoading />);
    expect(screen.getByRole("progressbar")).toBeInTheDocument();
  });

  it("shows the empty message when there are no rows", () => {
    render(
      <DataTable<Row>
        columns={columns}
        rows={[]}
        rowKey={(r) => r.id}
        emptyMessage="No staff yet."
      />,
    );
    expect(screen.getByText("No staff yet.")).toBeInTheDocument();
  });

  it("shows the error message and a retry button", async () => {
    const onRetry = vi.fn();
    render(
      <DataTable<Row>
        columns={columns}
        rows={undefined}
        rowKey={(r) => r.id}
        error={new Error("Missing user.view")}
        onRetry={onRetry}
      />,
    );
    expect(screen.getByText("Missing user.view")).toBeInTheDocument();
    screen.getByRole("button", { name: /try again/i }).click();
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("renders a row per item", () => {
    render(
      <DataTable<Row>
        columns={columns}
        rows={[{ id: "1", name: "Sara Khan" }, { id: "2", name: "Ali Raza" }]}
        rowKey={(r) => r.id}
      />,
    );
    expect(screen.getByText("Sara Khan")).toBeInTheDocument();
    expect(screen.getByText("Ali Raza")).toBeInTheDocument();
  });
});
