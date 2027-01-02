"use client";

import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { listAuditLog, type AuditEntry } from "@/lib/api/auditLog";

function escapeCsv(value: string): string {
  if (value.includes(",") || value.includes('"') || value.includes("\n")) {
    return `"${value.replaceAll('"', '""')}"`;
  }
  return value;
}

export default function OrganizationAuditLogPage() {
  const { accessToken } = useAuth();
  const [actorFilter, setActorFilter] = useState("");
  const [actionFilter, setActionFilter] = useState("");
  const [targetFilter, setTargetFilter] = useState("");
  const [fromDate, setFromDate] = useState("");
  const [toDate, setToDate] = useState("");
  const [extraPages, setExtraPages] = useState<AuditEntry[]>([]);
  const [loadingMore, setLoadingMore] = useState(false);

  const query = useQuery({
    queryKey: ["org-audit-log", accessToken],
    queryFn: () => listAuditLog(clientApiOrigin(), accessToken as string, { limit: 100 }),
    enabled: !!accessToken,
  });

  const allEntries = useMemo(() => {
    const base = query.data ?? [];
    if (extraPages.length === 0) return base;
    const seen = new Set(base.map((e) => e.id));
    return [...base, ...extraPages.filter((e) => !seen.has(e.id))];
  }, [query.data, extraPages]);

  const filtered = useMemo(() => {
    const actor = actorFilter.trim().toLowerCase();
    const action = actionFilter.trim().toLowerCase();
    const target = targetFilter.trim().toLowerCase();
    return allEntries.filter((entry) => {
      if (actor) {
        const hay = `${entry.actor_name ?? ""} ${entry.actor_user_id ?? ""}`.toLowerCase();
        if (!hay.includes(actor)) return false;
      }
      if (action && !entry.action.toLowerCase().includes(action)) return false;
      if (target) {
        const hay = `${entry.target_type} ${entry.target_id}`.toLowerCase();
        if (!hay.includes(target)) return false;
      }
      const day = entry.occurred_at.slice(0, 10);
      if (fromDate && day < fromDate) return false;
      if (toDate && day > toDate) return false;
      return true;
    });
  }, [allEntries, actorFilter, actionFilter, targetFilter, fromDate, toDate]);

  async function loadOlder() {
    if (!accessToken || allEntries.length === 0) return;
    setLoadingMore(true);
    try {
      const oldest = allEntries[allEntries.length - 1];
      const older = await listAuditLog(clientApiOrigin(), accessToken, {
        limit: 100,
        before: oldest.id,
      });
      if (older.length > 0) {
        setExtraPages((prev) => [...prev, ...older]);
      }
    } finally {
      setLoadingMore(false);
    }
  }

  function exportCsv() {
    const header = ["occurred_at", "actor_name", "actor_user_id", "action", "target_type", "target_id", "details"];
    const rows = filtered.map((e) =>
      [
        e.occurred_at,
        e.actor_name ?? "",
        e.actor_user_id ?? "",
        e.action,
        e.target_type,
        e.target_id,
        JSON.stringify(e.details ?? {}),
      ]
        .map(escapeCsv)
        .join(","),
    );
    const blob = new Blob([[header.join(","), ...rows].join("\n")], { type: "text/csv;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "audit-log.csv";
    a.click();
    URL.revokeObjectURL(url);
  }

  const columns: DataTableColumn<AuditEntry>[] = [
    {
      key: "occurred_at",
      header: "When",
      render: (row) => (
        <Typography variant="caption" sx={{ fontFamily: "monospace" }}>
          {row.occurred_at.replace("T", " ").slice(0, 19)}
        </Typography>
      ),
    },
    {
      key: "actor",
      header: "Actor",
      render: (row) => row.actor_name ?? row.actor_user_id ?? "System",
    },
    {
      key: "action",
      header: "Action",
      render: (row) => <Chip size="small" label={row.action} variant="outlined" />,
    },
    {
      key: "target",
      header: "Resource",
      render: (row) => (
        <Typography variant="caption" color="text.secondary">
          {row.target_type}: {row.target_id}
        </Typography>
      ),
    },
    {
      key: "details",
      header: "Details",
      render: (row) => (
        <Typography variant="caption" sx={{ fontFamily: "monospace", wordBreak: "break-all" }}>
          {JSON.stringify(row.details ?? {})}
        </Typography>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1.5}>
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Audit log
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Immutable record of administrative actions across your organisation.
          </Typography>
        </Stack>
        <Button
          variant="outlined"
          size="small"
          startIcon={<DownloadOutlinedIcon fontSize="small" />}
          disabled={filtered.length === 0}
          onClick={exportCsv}
        >
          Export CSV
        </Button>
      </Stack>

      <GlassCard sx={{ p: 2.5 }}>
        <Stack direction={{ xs: "column", md: "row" }} spacing={1.5}>
          <TextField
            label="Actor"
            placeholder="Name or user ID"
            size="small"
            fullWidth
            value={actorFilter}
            onChange={(e) => setActorFilter(e.target.value)}
          />
          <TextField
            label="Action"
            placeholder="e.g. role.assigned"
            size="small"
            fullWidth
            value={actionFilter}
            onChange={(e) => setActionFilter(e.target.value)}
          />
          <TextField
            label="Resource"
            placeholder="e.g. user, course"
            size="small"
            fullWidth
            value={targetFilter}
            onChange={(e) => setTargetFilter(e.target.value)}
          />
          <TextField
            label="From"
            type="date"
            size="small"
            InputLabelProps={{ shrink: true }}
            value={fromDate}
            onChange={(e) => setFromDate(e.target.value)}
          />
          <TextField
            label="To"
            type="date"
            size="small"
            InputLabelProps={{ shrink: true }}
            value={toDate}
            onChange={(e) => setToDate(e.target.value)}
          />
        </Stack>
      </GlassCard>

      <GlassCard sx={{ p: 2.5 }}>
        {query.isLoading ? (
          <Stack sx={{ py: 4, alignItems: "center" }}>
            <CircularProgress size={24} />
          </Stack>
        ) : (
          <Stack spacing={2}>
            <DataTable
              rows={filtered}
              columns={columns}
              rowKey={(row) => row.id}
              emptyMessage="No audit log entries match the current filters."
            />
            {allEntries.length >= 100 ? (
              <Box sx={{ display: "flex", justifyContent: "center" }}>
                <Button size="small" variant="outlined" disabled={loadingMore} onClick={loadOlder}>
                  {loadingMore ? "Loading…" : "Load older entries"}
                </Button>
              </Box>
            ) : null}
          </Stack>
        )}
      </GlassCard>
    </Stack>
  );
}
