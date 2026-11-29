"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import IconButton from "@mui/material/IconButton";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Checkbox from "@mui/material/Checkbox";
import FormControlLabel from "@mui/material/FormControlLabel";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  createGradeScale,
  deleteGradeScale,
  listGradeScales,
} from "@/lib/api/gradeScales";
import {
  createCalculationFormula,
  deleteCalculationFormula,
  listCalculationFormulas,
} from "@/lib/api/calculationFormulas";
import { ApiError } from "@/lib/api/http";
import type {
  CalculationFormula,
  GradeBandInput,
  GradeScale,
  RepeatedCoursePolicy,
  RoundingMode,
} from "@/lib/api/types";

const EMPTY_BAND: GradeBandInput = { min_percent: 0, max_percent: 100, label: "", is_passing: true };

function GradeScalesSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [name, setName] = useState("");
  const [isDefault, setIsDefault] = useState(false);
  const [bands, setBands] = useState<GradeBandInput[]>([{ ...EMPTY_BAND }]);

  const scalesQuery = useQuery({
    queryKey: ["grade-scales", accessToken],
    queryFn: () => listGradeScales(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  function resetForm() {
    setName("");
    setIsDefault(false);
    setBands([{ ...EMPTY_BAND }]);
  }

  function updateBand(index: number, patch: Partial<GradeBandInput>) {
    setBands((current) => current.map((band, i) => (i === index ? { ...band, ...patch } : band)));
  }

  const createMutation = useMutation({
    mutationFn: () =>
      createGradeScale(clientApiOrigin(), accessToken as string, { name, is_default: isDefault, bands }),
    onSuccess: (scale) => {
      showToast(`${scale.name} created.`, "success");
      setDialogOpen(false);
      resetForm();
      queryClient.invalidateQueries({ queryKey: ["grade-scales"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not create this grade scale.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteGradeScale(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Grade scale deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["grade-scales"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this grade scale.", "error");
    },
  });

  const columns: DataTableColumn<GradeScale>[] = [
    { key: "name", header: "Name", render: (s) => s.name },
    {
      key: "default",
      header: "Default",
      render: (s) => (s.is_default ? <Chip size="small" label="Default" color="primary" /> : "—"),
    },
    {
      key: "bands",
      header: "Bands",
      render: (s) => s.bands.map((b) => b.label).join(", "),
    },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (s) => (
        <IconButton
          size="small"
          aria-label="Delete grade scale"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(s.id)}
        >
          <DeleteOutlineIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          Grade scales
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>

      <DataTable
        columns={columns}
        rows={scalesQuery.data}
        rowKey={(s) => s.id}
        isLoading={scalesQuery.isPending}
        error={scalesQuery.error as Error | null}
        onRetry={() => scalesQuery.refetch()}
        emptyMessage="No grade scales yet."
      />

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="sm">
        <DialogTitle>Add grade scale</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField label="Name" value={name} onChange={(e) => setName(e.target.value)} size="small" fullWidth />
            <FormControlLabel
              control={<Checkbox checked={isDefault} onChange={(e) => setIsDefault(e.target.checked)} />}
              label="Default scale"
            />
            <Divider />
            <Typography variant="body2" color="text.secondary">
              Bands (sorted by minimum percent; must not overlap)
            </Typography>
            {bands.map((band, index) => (
              <Stack key={index} direction="row" spacing={1} alignItems="center">
                <TextField
                  label="Min %"
                  type="number"
                  size="small"
                  value={band.min_percent}
                  onChange={(e) => updateBand(index, { min_percent: Number(e.target.value) })}
                  sx={{ width: 90 }}
                />
                <TextField
                  label="Max %"
                  type="number"
                  size="small"
                  value={band.max_percent}
                  onChange={(e) => updateBand(index, { max_percent: Number(e.target.value) })}
                  sx={{ width: 90 }}
                />
                <TextField
                  label="Label"
                  size="small"
                  value={band.label}
                  onChange={(e) => updateBand(index, { label: e.target.value })}
                  sx={{ width: 90 }}
                />
                <FormControlLabel
                  control={
                    <Checkbox
                      size="small"
                      checked={band.is_passing ?? true}
                      onChange={(e) => updateBand(index, { is_passing: e.target.checked })}
                    />
                  }
                  label="Pass"
                />
                <IconButton
                  size="small"
                  aria-label="Remove band"
                  disabled={bands.length === 1}
                  onClick={() => setBands((current) => current.filter((_, i) => i !== index))}
                >
                  <DeleteOutlineIcon fontSize="small" />
                </IconButton>
              </Stack>
            ))}
            <Button
              size="small"
              startIcon={<AddOutlinedIcon />}
              onClick={() => setBands((current) => [...current, { ...EMPTY_BAND }])}
              sx={{ alignSelf: "flex-start" }}
            >
              Add band
            </Button>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!name || bands.some((b) => !b.label) || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}

const REPEATED_COURSE_POLICIES: RepeatedCoursePolicy[] = ["best", "latest", "average"];
const ROUNDING_MODES: RoundingMode[] = ["nearest", "up", "down", "none"];

function CalculationFormulasSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({
    name: "",
    isDefault: false,
    formula: "band_grade_points",
    graceMarks: "0",
    repeatedCoursePolicy: "best" as RepeatedCoursePolicy,
    roundingMode: "nearest" as RoundingMode,
    decimalPlaces: "2",
  });

  const formulasQuery = useQuery({
    queryKey: ["calculation-formulas", accessToken],
    queryFn: () => listCalculationFormulas(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createCalculationFormula(clientApiOrigin(), accessToken as string, {
        name: form.name,
        is_default: form.isDefault,
        formula: form.formula,
        grace_marks: Number(form.graceMarks),
        repeated_course_policy: form.repeatedCoursePolicy,
        rounding_mode: form.roundingMode,
        decimal_places: Number(form.decimalPlaces),
      }),
    onSuccess: (formula) => {
      showToast(`${formula.name} created.`, "success");
      setDialogOpen(false);
      queryClient.invalidateQueries({ queryKey: ["calculation-formulas"] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not create this calculation formula.",
        "error",
      );
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteCalculationFormula(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Calculation formula deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["calculation-formulas"] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not delete this calculation formula.",
        "error",
      );
    },
  });

  const columns: DataTableColumn<CalculationFormula>[] = [
    { key: "name", header: "Name", render: (f) => f.name },
    {
      key: "default",
      header: "Default",
      render: (f) => (f.is_default ? <Chip size="small" label="Default" color="primary" /> : "—"),
    },
    { key: "formula", header: "Formula", render: (f) => f.formula },
    { key: "policy", header: "Repeated course", render: (f) => f.repeated_course_policy },
    { key: "rounding", header: "Rounding", render: (f) => f.rounding_mode },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (f) => (
        <IconButton
          size="small"
          aria-label="Delete calculation formula"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(f.id)}
        >
          <DeleteOutlineIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          Calculation formulas
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>

      <DataTable
        columns={columns}
        rows={formulasQuery.data}
        rowKey={(f) => f.id}
        isLoading={formulasQuery.isPending}
        error={formulasQuery.error as Error | null}
        onRetry={() => formulasQuery.refetch()}
        emptyMessage="No calculation formulas yet."
      />

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="sm">
        <DialogTitle>Add calculation formula</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Name"
              size="small"
              fullWidth
              value={form.name}
              onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
            />
            <FormControlLabel
              control={
                <Checkbox
                  checked={form.isDefault}
                  onChange={(e) => setForm((f) => ({ ...f, isDefault: e.target.checked }))}
                />
              }
              label="Default formula"
            />
            <TextField
              label="Formula"
              size="small"
              fullWidth
              multiline
              minRows={2}
              value={form.formula}
              onChange={(e) => setForm((f) => ({ ...f, formula: e.target.value }))}
              helperText="e.g. min(4.0, band_grade_points + grace_marks / 25.0) — validated server-side."
            />
            <Stack direction="row" spacing={2}>
              <TextField
                label="Grace marks"
                type="number"
                size="small"
                value={form.graceMarks}
                onChange={(e) => setForm((f) => ({ ...f, graceMarks: e.target.value }))}
              />
              <TextField
                label="Decimal places"
                type="number"
                size="small"
                value={form.decimalPlaces}
                onChange={(e) => setForm((f) => ({ ...f, decimalPlaces: e.target.value }))}
              />
            </Stack>
            <Stack direction="row" spacing={2}>
              <TextField
                select
                label="Repeated course policy"
                size="small"
                fullWidth
                value={form.repeatedCoursePolicy}
                onChange={(e) =>
                  setForm((f) => ({ ...f, repeatedCoursePolicy: e.target.value as RepeatedCoursePolicy }))
                }
              >
                {REPEATED_COURSE_POLICIES.map((policy) => (
                  <MenuItem key={policy} value={policy}>
                    {policy}
                  </MenuItem>
                ))}
              </TextField>
              <TextField
                select
                label="Rounding mode"
                size="small"
                fullWidth
                value={form.roundingMode}
                onChange={(e) => setForm((f) => ({ ...f, roundingMode: e.target.value as RoundingMode }))}
              >
                {ROUNDING_MODES.map((mode) => (
                  <MenuItem key={mode} value={mode}>
                    {mode}
                  </MenuItem>
                ))}
              </TextField>
            </Stack>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.name || !form.formula || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}

export default function OrganizationGradingPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Grading
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Grade scales and the GPA calculation rules that use them. Assigning either to a
          campus/department/program scope isn&apos;t supported by this screen yet — every
          scale and formula created here is organisation-wide.
        </Typography>
      </Stack>

      <GradeScalesSection />
      <CalculationFormulasSection />
    </Stack>
  );
}
