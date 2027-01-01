"use client";

import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableContainer from "@mui/material/TableContainer";
import TableHead from "@mui/material/TableHead";
import TablePagination from "@mui/material/TablePagination";
import TableRow from "@mui/material/TableRow";
import Box from "@mui/material/Box";
import CircularProgress from "@mui/material/CircularProgress";
import LinearProgress from "@mui/material/LinearProgress";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import RefreshOutlinedIcon from "@mui/icons-material/RefreshOutlined";

export type DataTableColumn<Row> = {
  key: string;
  header: string;
  align?: "left" | "right" | "center";
  render: (row: Row) => React.ReactNode;
};

export type DataTablePagination =
  | {
      mode: "offset";
      page: number;
      pageSize: number;
      total: number;
      onPageChange: (page: number) => void;
      onPageSizeChange?: (pageSize: number) => void;
      pageSizeOptions?: number[];
    }
  | {
      mode: "cursor";
      hasPrevious: boolean;
      hasNext: boolean;
      onPrevious: () => void;
      onNext: () => void;
      total?: number;
    };

export type DataTableProps<Row> = {
  columns: DataTableColumn<Row>[];
  rows: Row[] | undefined;
  rowKey: (row: Row) => string;
  isLoading?: boolean;
  /** True while fetching a subsequent page without blanking current rows. */
  isFetching?: boolean;
  error?: Error | null;
  onRetry?: () => void;
  emptyMessage?: string;
  pagination?: DataTablePagination;
};

/**
 * Thin MUI `Table` wrapper with the three states every real-data screen
 * needs (loading, error-with-retry, empty) and optional server-side
 * offset or cursor pagination.
 */
export default function DataTable<Row>({
  columns,
  rows,
  rowKey,
  isLoading = false,
  isFetching = false,
  error = null,
  onRetry,
  emptyMessage = "Nothing here yet.",
  pagination,
}: DataTableProps<Row>) {
  if (isLoading) {
    return (
      <Box sx={{ display: "grid", placeItems: "center", py: 6 }}>
        <CircularProgress size={28} />
      </Box>
    );
  }

  if (error) {
    return (
      <Box sx={{ display: "grid", placeItems: "center", gap: 1.5, py: 6, textAlign: "center" }}>
        <Typography variant="body2" color="error">
          {error.message || "Something went wrong loading this data."}
        </Typography>
        {onRetry ? (
          <Button size="small" startIcon={<RefreshOutlinedIcon />} onClick={onRetry}>
            Try again
          </Button>
        ) : null}
      </Box>
    );
  }

  if (!rows || rows.length === 0) {
    return (
      <Box sx={{ display: "grid", placeItems: "center", py: 6 }}>
        <Typography variant="body2" color="text.secondary">
          {emptyMessage}
        </Typography>
      </Box>
    );
  }

  return (
    <Box>
      {isFetching ? <LinearProgress aria-label="Loading page" /> : null}
      <TableContainer sx={{ opacity: isFetching ? 0.65 : 1, transition: "opacity 150ms ease" }}>
        <Table size="small">
          <TableHead>
            <TableRow>
              {columns.map((column) => (
                <TableCell key={column.key} align={column.align ?? "left"}>
                  {column.header}
                </TableCell>
              ))}
            </TableRow>
          </TableHead>
          <TableBody>
            {rows.map((row) => (
              <TableRow key={rowKey(row)} hover>
                {columns.map((column) => (
                  <TableCell key={column.key} align={column.align ?? "left"}>
                    {column.render(row)}
                  </TableCell>
                ))}
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </TableContainer>

      {pagination?.mode === "offset" ? (
        <TablePagination
          component="div"
          count={pagination.total}
          page={pagination.page}
          rowsPerPage={pagination.pageSize}
          rowsPerPageOptions={pagination.pageSizeOptions ?? [25, 50, 100]}
          onPageChange={(_, nextPage) => pagination.onPageChange(nextPage)}
          onRowsPerPageChange={
            pagination.onPageSizeChange
              ? (event) => pagination.onPageSizeChange?.(Number(event.target.value))
              : undefined
          }
        />
      ) : null}

      {pagination?.mode === "cursor" ? (
        <Stack
          direction="row"
          alignItems="center"
          justifyContent="space-between"
          sx={{ px: 2, py: 1.25, borderTop: "1px solid", borderColor: "divider" }}
        >
          <Typography variant="caption" color="text.secondary">
            {pagination.total !== undefined ? `${pagination.total} total` : ""}
          </Typography>
          <Stack direction="row" spacing={1}>
            <Button
              size="small"
              variant="outlined"
              disabled={!pagination.hasPrevious || isFetching}
              onClick={pagination.onPrevious}
            >
              Previous
            </Button>
            <Button
              size="small"
              variant="outlined"
              disabled={!pagination.hasNext || isFetching}
              onClick={pagination.onNext}
            >
              Next
            </Button>
          </Stack>
        </Stack>
      ) : null}
    </Box>
  );
}
