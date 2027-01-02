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
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import Chip from "@mui/material/Chip";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import RuleOutlinedIcon from "@mui/icons-material/RuleOutlined";
import PlayArrowOutlinedIcon from "@mui/icons-material/PlayArrowOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import AcademicYearRolloverSection from "@/components/organization/AcademicYearRolloverSection";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { listPrograms } from "@/lib/api/programs";
import { listAcademicYears } from "@/lib/api/academicYears";
import {
  createProgramLevel,
  deleteProgramLevel,
  getPromotionRule,
  listProgramLevels,
  promoteLevel,
  setPromotionRule,
} from "@/lib/api/promotion";
import { ApiError } from "@/lib/api/http";
import type { ProgramLevel, PromotionRecord } from "@/lib/api/types";

function RuleDialog({ level, onClose }: { level: ProgramLevel; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [minToPromote, setMinToPromote] = useState("2.0");
  const [minDistinction, setMinDistinction] = useState("");
  const [minProbation, setMinProbation] = useState("");

  const ruleQuery = useQuery({
    queryKey: ["promotion-rule", level.id, accessToken],
    queryFn: () => getPromotionRule(clientApiOrigin(), accessToken as string, level.id),
    enabled: !!accessToken,
    retry: false,
  });

  const saveMutation = useMutation({
    mutationFn: () =>
      setPromotionRule(clientApiOrigin(), accessToken as string, level.id, {
        min_gpa_to_promote: Number(minToPromote),
        min_gpa_for_distinction: minDistinction ? Number(minDistinction) : undefined,
        min_gpa_for_probation: minProbation ? Number(minProbation) : undefined,
      }),
    onSuccess: () => {
      showToast("Promotion rule saved.", "success");
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save this rule.", "error");
    },
  });

  const rule = ruleQuery.data;
  const initial = rule
    ? { minToPromote: rule.min_gpa_to_promote, minDistinction: rule.min_gpa_for_distinction, minProbation: rule.min_gpa_for_probation }
    : null;

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Promotion rule — {level.name}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          {ruleQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Loading…
            </Typography>
          ) : (
            <>
              {initial ? (
                <Typography variant="caption" color="text.secondary">
                  Currently: promote at {initial.minToPromote}
                  {initial.minDistinction ? `, distinction at ${initial.minDistinction}` : ""}
                  {initial.minProbation ? `, probation at ${initial.minProbation}` : ""}.
                </Typography>
              ) : (
                <Typography variant="caption" color="text.secondary">
                  No rule configured yet for this level.
                </Typography>
              )}
              <TextField
                label="Minimum CGPA to promote"
                type="number"
                size="small"
                value={minToPromote}
                onChange={(e) => setMinToPromote(e.target.value)}
              />
              <TextField
                label="Minimum CGPA for distinction (optional)"
                type="number"
                size="small"
                value={minDistinction}
                onChange={(e) => setMinDistinction(e.target.value)}
              />
              <TextField
                label="Minimum CGPA for probation (optional)"
                type="number"
                size="small"
                value={minProbation}
                onChange={(e) => setMinProbation(e.target.value)}
              />
            </>
          )}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={saveMutation.isPending} onClick={() => saveMutation.mutate()}>
          Save
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function PromoteDialog({ level, onClose }: { level: ProgramLevel; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [termId, setTermId] = useState("");
  const [records, setRecords] = useState<PromotionRecord[] | null>(null);

  const yearsQuery = useQuery({
    queryKey: ["academic-years", accessToken],
    queryFn: () => listAcademicYears(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });
  const terms = yearsQuery.data?.flatMap((year) => year.terms) ?? [];

  const promoteMutation = useMutation({
    mutationFn: () => promoteLevel(clientApiOrigin(), accessToken as string, level.id, termId),
    onSuccess: (result) => {
      setRecords(result);
      showToast(`Evaluated ${result.length} student(s).`, "success");
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not run promotion.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>Run promotion — {level.name}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField
            select
            label="Term"
            size="small"
            value={termId}
            onChange={(e) => setTermId(e.target.value)}
            disabled={yearsQuery.isPending}
            helperText="Evaluates every active student currently at this level against its rule."
          >
            {terms.map((term) => (
              <MenuItem key={term.id} value={term.id}>
                {term.name}
              </MenuItem>
            ))}
          </TextField>
          <Button
            variant="contained"
            startIcon={<PlayArrowOutlinedIcon />}
            disabled={!termId || promoteMutation.isPending}
            onClick={() => promoteMutation.mutate()}
            sx={{ alignSelf: "flex-start" }}
          >
            Run promotion
          </Button>

          {records ? (
            records.length === 0 ? (
              <Typography variant="body2" color="text.secondary">
                No students evaluated (none active at this level with published results).
              </Typography>
            ) : (
              <Table size="small">
                <TableHead>
                  <TableRow>
                    <TableCell>Student</TableCell>
                    <TableCell>CGPA</TableCell>
                    <TableCell>Outcome</TableCell>
                    <TableCell>To level</TableCell>
                  </TableRow>
                </TableHead>
                <TableBody>
                  {records.map((r) => (
                    <TableRow key={r.id}>
                      <TableCell>{r.student_name}</TableCell>
                      <TableCell>{r.cgpa_at_evaluation.toFixed(2)}</TableCell>
                      <TableCell>
                        <Chip size="small" label={r.outcome} />
                      </TableCell>
                      <TableCell>{r.to_level_name ?? "—"}</TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )
          ) : null}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}

export default function OrganizationPromotionPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [programId, setProgramId] = useState("");
  const [levelDialogOpen, setLevelDialogOpen] = useState(false);
  const [levelForm, setLevelForm] = useState({ name: "", sequence: "1" });
  const [ruleFor, setRuleFor] = useState<ProgramLevel | null>(null);
  const [promoteFor, setPromoteFor] = useState<ProgramLevel | null>(null);

  const programsQuery = useQuery({
    queryKey: ["programs", accessToken],
    queryFn: () => listPrograms(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const levelsQuery = useQuery({
    queryKey: ["program-levels", programId, accessToken],
    queryFn: () => listProgramLevels(clientApiOrigin(), accessToken as string, programId),
    enabled: !!accessToken && !!programId,
  });

  const createLevelMutation = useMutation({
    mutationFn: () =>
      createProgramLevel(clientApiOrigin(), accessToken as string, programId, {
        name: levelForm.name,
        sequence: Number(levelForm.sequence),
      }),
    onSuccess: () => {
      showToast("Level added.", "success");
      setLevelDialogOpen(false);
      setLevelForm({ name: "", sequence: "1" });
      queryClient.invalidateQueries({ queryKey: ["program-levels", programId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this level.", "error");
    },
  });

  const deleteLevelMutation = useMutation({
    mutationFn: (levelId: string) =>
      deleteProgramLevel(clientApiOrigin(), accessToken as string, programId, levelId),
    onSuccess: () => {
      showToast("Level deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["program-levels", programId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this level.", "error");
    },
  });

  const columns: DataTableColumn<ProgramLevel>[] = [
    { key: "sequence", header: "#", render: (l) => l.sequence },
    { key: "name", header: "Name", render: (l) => l.name },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (l) => (
        <Stack direction="row" spacing={0.5} justifyContent="flex-end">
          <IconButton size="small" aria-label="Promotion rule" onClick={() => setRuleFor(l)}>
            <RuleOutlinedIcon fontSize="small" />
          </IconButton>
          <IconButton size="small" aria-label="Run promotion" onClick={() => setPromoteFor(l)}>
            <PlayArrowOutlinedIcon fontSize="small" />
          </IconButton>
          <IconButton
            size="small"
            aria-label="Delete level"
            disabled={deleteLevelMutation.isPending}
            onClick={() => deleteLevelMutation.mutate(l.id)}
          >
            <DeleteOutlineIcon fontSize="small" />
          </IconButton>
        </Stack>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Promotion
        </Typography>
        <Typography variant="body2" color="text.secondary">
          A program&apos;s levels, each with its own promote/distinction/probation CGPA
          thresholds. Moving a single student between levels by hand
          (<code>PUT /v1/students/&#123;id&#125;/level</code>) isn&apos;t wired here — only the
          batch promotion run below.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <TextField
          select
          label="Program"
          size="small"
          sx={{ minWidth: 240, mb: 2 }}
          value={programId}
          onChange={(e) => setProgramId(e.target.value)}
          disabled={programsQuery.isPending}
        >
          {programsQuery.data?.map((program) => (
            <MenuItem key={program.id} value={program.id}>
              {program.code} — {program.name}
            </MenuItem>
          ))}
        </TextField>

        {programId ? (
          <>
            <Stack direction="row" justifyContent="flex-end" sx={{ mb: 1 }}>
              <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setLevelDialogOpen(true)}>
                Add level
              </Button>
            </Stack>
            <DataTable
              columns={columns}
              rows={levelsQuery.data}
              rowKey={(l) => l.id}
              isLoading={levelsQuery.isPending}
              error={levelsQuery.error as Error | null}
              onRetry={() => levelsQuery.refetch()}
              emptyMessage="No levels yet for this program — add the first one above."
            />
          </>
        ) : (
          <Typography variant="body2" color="text.secondary">
            Pick a program to manage its levels.
          </Typography>
        )}
      </GlassCard>

      <AcademicYearRolloverSection />

      <Dialog open={levelDialogOpen} onClose={() => setLevelDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add level</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Name"
              placeholder="Year 1"
              size="small"
              fullWidth
              value={levelForm.name}
              onChange={(e) => setLevelForm((f) => ({ ...f, name: e.target.value }))}
            />
            <TextField
              label="Sequence"
              type="number"
              size="small"
              fullWidth
              value={levelForm.sequence}
              onChange={(e) => setLevelForm((f) => ({ ...f, sequence: e.target.value }))}
              helperText="1 is the first level a student is admitted at."
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setLevelDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!levelForm.name || createLevelMutation.isPending}
            onClick={() => createLevelMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>

      {ruleFor ? <RuleDialog level={ruleFor} onClose={() => setRuleFor(null)} /> : null}
      {promoteFor ? <PromoteDialog level={promoteFor} onClose={() => setPromoteFor(null)} /> : null}
    </Stack>
  );
}
