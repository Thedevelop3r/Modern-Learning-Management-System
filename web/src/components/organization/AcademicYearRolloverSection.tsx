"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import FormControlLabel from "@mui/material/FormControlLabel";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import AutorenewOutlinedIcon from "@mui/icons-material/AutorenewOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  listAcademicYears,
  rolloverAcademicYear,
  type AcademicYearRolloverResult,
} from "@/lib/api/academicYears";

export default function AcademicYearRolloverSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [sourceYearId, setSourceYearId] = useState("");
  const [targetYearId, setTargetYearId] = useState("");
  const [cloneOfferings, setCloneOfferings] = useState(true);
  const [cloneTimetables, setCloneTimetables] = useState(true);
  const [setTargetCurrent, setSetTargetCurrent] = useState(true);
  const [lastResult, setLastResult] = useState<AcademicYearRolloverResult | null>(null);

  const yearsQuery = useQuery({
    queryKey: ["academic-years", accessToken],
    queryFn: () => listAcademicYears(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const rolloverMutation = useMutation({
    mutationFn: () =>
      rolloverAcademicYear(clientApiOrigin(), accessToken as string, {
        source_year_id: sourceYearId,
        target_year_id: targetYearId,
        clone_offerings_and_sections: cloneOfferings,
        clone_timetables: cloneOfferings && cloneTimetables,
        set_target_as_current: setTargetCurrent,
      }),
    onSuccess: (result) => {
      setLastResult(result);
      showToast("Academic year rollover completed.", "success");
      queryClient.invalidateQueries({ queryKey: ["academic-years"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Academic year rollover failed.", "error");
    },
  });

  const years = yearsQuery.data ?? [];
  const canRun =
    !!sourceYearId &&
    !!targetYearId &&
    sourceYearId !== targetYearId &&
    !rolloverMutation.isPending;

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2}>
        <Stack>
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            Academic year rollover wizard
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Clone course offerings, sections, and weekly timetable templates from a completed
            academic year into the next academic year and switch the active year in one step.
          </Typography>
        </Stack>

        <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
          <TextField
            select
            label="Source academic year"
            size="small"
            fullWidth
            value={sourceYearId}
            onChange={(e) => setSourceYearId(e.target.value)}
          >
            {years.map((y) => (
              <MenuItem key={y.id} value={y.id}>
                {y.name} {y.is_current ? "(Current)" : ""}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            select
            label="Target academic year"
            size="small"
            fullWidth
            value={targetYearId}
            onChange={(e) => setTargetYearId(e.target.value)}
          >
            {years.map((y) => (
              <MenuItem key={y.id} value={y.id}>
                {y.name} {y.is_current ? "(Current)" : ""}
              </MenuItem>
            ))}
          </TextField>
        </Stack>

        <Stack spacing={0.5}>
          <FormControlLabel
            control={
              <Checkbox
                checked={cloneOfferings}
                onChange={(e) => setCloneOfferings(e.target.checked)}
              />
            }
            label="Clone course offerings and sections into matching target terms"
          />
          <FormControlLabel
            control={
              <Checkbox
                checked={cloneTimetables}
                disabled={!cloneOfferings}
                onChange={(e) => setCloneTimetables(e.target.checked)}
              />
            }
            label="Clone weekly timetable periods for newly created sections"
          />
          <FormControlLabel
            control={
              <Checkbox
                checked={setTargetCurrent}
                onChange={(e) => setSetTargetCurrent(e.target.checked)}
              />
            }
            label="Mark target academic year as the current active year"
          />
        </Stack>

        {lastResult && (
          <Alert severity="success">
            Rollover complete: {lastResult.cloned_offerings} offering(s),{" "}
            {lastResult.cloned_sections} section(s), and {lastResult.cloned_timetable_periods}{" "}
            timetable period(s) cloned
            {lastResult.target_marked_current ? "; target year is now active." : "."}
          </Alert>
        )}

        <Stack direction="row" justifyContent="flex-end">
          <Button
            variant="contained"
            startIcon={<AutorenewOutlinedIcon />}
            disabled={!canRun}
            onClick={() => rolloverMutation.mutate()}
          >
            Run academic year rollover
          </Button>
        </Stack>
      </Stack>
    </GlassCard>
  );
}
