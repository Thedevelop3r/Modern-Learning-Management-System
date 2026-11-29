"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import IconButton from "@mui/material/IconButton";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { listOfferings } from "@/lib/api/offerings";
import { listSections } from "@/lib/api/sections";
import { createPeriod, deletePeriod, listPeriods } from "@/lib/api/timetable";
import { ApiError } from "@/lib/api/http";
import type { TimetablePeriod } from "@/lib/api/types";

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

export default function OrganizationTimetablePage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [offeringId, setOfferingId] = useState("");
  const [sectionId, setSectionId] = useState("");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ dayOfWeek: "1", startsAt: "08:30", endsAt: "09:15", location: "" });

  const offeringsQuery = useQuery({
    queryKey: ["offerings", accessToken],
    queryFn: () => listOfferings(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const sectionsQuery = useQuery({
    queryKey: ["sections", offeringId, accessToken],
    queryFn: () => listSections(clientApiOrigin(), accessToken as string, offeringId),
    enabled: !!accessToken && !!offeringId,
  });

  const periodsQuery = useQuery({
    queryKey: ["timetable", sectionId, accessToken],
    queryFn: () => listPeriods(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken && !!sectionId,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createPeriod(clientApiOrigin(), accessToken as string, sectionId, {
        day_of_week: Number(form.dayOfWeek),
        starts_at: form.startsAt,
        ends_at: form.endsAt,
        location: form.location || undefined,
      }),
    onSuccess: () => {
      showToast("Period added.", "success");
      setDialogOpen(false);
      setForm({ dayOfWeek: "1", startsAt: "08:30", endsAt: "09:15", location: "" });
      queryClient.invalidateQueries({ queryKey: ["timetable", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this period.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deletePeriod(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Period deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["timetable", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this period.", "error");
    },
  });

  const columns: DataTableColumn<TimetablePeriod>[] = [
    { key: "day", header: "Day", render: (p) => DAYS[p.day_of_week] },
    { key: "time", header: "Time", render: (p) => `${p.starts_at}–${p.ends_at}` },
    { key: "location", header: "Location", render: (p) => p.location ?? "—" },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (p) => (
        <IconButton
          size="small"
          aria-label="Delete period"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(p.id)}
        >
          <DeleteOutlineIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Timetable
        </Typography>
        <Typography variant="body2" color="text.secondary">
          A section&apos;s weekly meeting periods. Clash detection against a double-booked room
          or teacher happens server-side on save.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Stack direction="row" spacing={2} sx={{ mb: 2 }}>
          <TextField
            select
            label="Offering"
            size="small"
            sx={{ minWidth: 260 }}
            value={offeringId}
            onChange={(e) => {
              setOfferingId(e.target.value);
              setSectionId("");
            }}
            disabled={offeringsQuery.isPending}
          >
            {offeringsQuery.data?.map((offering) => (
              <MenuItem key={offering.id} value={offering.id}>
                {offering.course_code} — {offering.term_name}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            select
            label="Section"
            size="small"
            sx={{ minWidth: 160 }}
            value={sectionId}
            onChange={(e) => setSectionId(e.target.value)}
            disabled={!offeringId || sectionsQuery.isPending}
          >
            {sectionsQuery.data?.map((section) => (
              <MenuItem key={section.id} value={section.id}>
                {section.code}
              </MenuItem>
            ))}
          </TextField>
        </Stack>

        {sectionId ? (
          <>
            <Stack direction="row" justifyContent="flex-end" sx={{ mb: 1 }}>
              <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
                Add period
              </Button>
            </Stack>
            <DataTable
              columns={columns}
              rows={periodsQuery.data}
              rowKey={(p) => p.id}
              isLoading={periodsQuery.isPending}
              error={periodsQuery.error as Error | null}
              onRetry={() => periodsQuery.refetch()}
              emptyMessage="No periods scheduled yet for this section."
            />
          </>
        ) : (
          <Typography variant="body2" color="text.secondary">
            Pick an offering and section to manage its timetable.
          </Typography>
        )}
      </GlassCard>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add period</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              select
              label="Day"
              size="small"
              fullWidth
              value={form.dayOfWeek}
              onChange={(e) => setForm((f) => ({ ...f, dayOfWeek: e.target.value }))}
            >
              {DAYS.map((day, index) => (
                <MenuItem key={day} value={index}>
                  {day}
                </MenuItem>
              ))}
            </TextField>
            <Stack direction="row" spacing={2}>
              <TextField
                label="Starts at"
                placeholder="08:30"
                size="small"
                fullWidth
                value={form.startsAt}
                onChange={(e) => setForm((f) => ({ ...f, startsAt: e.target.value }))}
              />
              <TextField
                label="Ends at"
                placeholder="09:15"
                size="small"
                fullWidth
                value={form.endsAt}
                onChange={(e) => setForm((f) => ({ ...f, endsAt: e.target.value }))}
              />
            </Stack>
            <TextField
              label="Location (optional)"
              size="small"
              fullWidth
              value={form.location}
              onChange={(e) => setForm((f) => ({ ...f, location: e.target.value }))}
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.startsAt || !form.endsAt || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
