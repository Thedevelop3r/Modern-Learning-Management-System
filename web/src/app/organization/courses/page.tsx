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
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GroupsOutlinedIcon from "@mui/icons-material/GroupsOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createCourse, deleteCourse, listCourses } from "@/lib/api/courses";
import { createOffering, deleteOffering, listOfferings } from "@/lib/api/offerings";
import { createSection, deleteSection, listSections } from "@/lib/api/sections";
import { listAcademicYears } from "@/lib/api/academicYears";
import { ApiError } from "@/lib/api/http";
import type { Course, Offering, Section } from "@/lib/api/types";

function SectionsDialog({ offering, onClose }: { offering: Offering; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [addOpen, setAddOpen] = useState(false);
  const [form, setForm] = useState({ code: "", capacity: "" });

  const sectionsQuery = useQuery({
    queryKey: ["sections", offering.id, accessToken],
    queryFn: () => listSections(clientApiOrigin(), accessToken as string, offering.id),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createSection(clientApiOrigin(), accessToken as string, offering.id, {
        code: form.code,
        capacity: form.capacity ? Number(form.capacity) : undefined,
      }),
    onSuccess: () => {
      showToast("Section added.", "success");
      setAddOpen(false);
      setForm({ code: "", capacity: "" });
      queryClient.invalidateQueries({ queryKey: ["sections", offering.id] });
      queryClient.invalidateQueries({ queryKey: ["offerings"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this section.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteSection(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Section deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["sections", offering.id] });
      queryClient.invalidateQueries({ queryKey: ["offerings"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this section.", "error");
    },
  });

  const columns: DataTableColumn<Section>[] = [
    { key: "code", header: "Code", render: (s) => s.code },
    { key: "capacity", header: "Capacity", render: (s) => s.capacity ?? "No limit" },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (s) => (
        <IconButton
          size="small"
          aria-label="Delete section"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(s.id)}
        >
          <DeleteOutlineIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  return (
    <>
      <Dialog open onClose={onClose} fullWidth maxWidth="sm">
        <DialogTitle>
          Sections — {offering.course_code} ({offering.term_name})
        </DialogTitle>
        <DialogContent>
          <Stack spacing={2}>
            <Stack direction="row" justifyContent="flex-end">
              <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setAddOpen(true)}>
                Add section
              </Button>
            </Stack>
            <DataTable
              columns={columns}
              rows={sectionsQuery.data}
              rowKey={(s) => s.id}
              isLoading={sectionsQuery.isPending}
              error={sectionsQuery.error as Error | null}
              onRetry={() => sectionsQuery.refetch()}
              emptyMessage="No sections yet."
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={onClose}>Close</Button>
        </DialogActions>
      </Dialog>

      <Dialog open={addOpen} onClose={() => setAddOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add section</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Code"
              placeholder="A"
              size="small"
              fullWidth
              value={form.code}
              onChange={(e) => setForm((f) => ({ ...f, code: e.target.value }))}
            />
            <TextField
              label="Capacity (optional)"
              type="number"
              size="small"
              fullWidth
              value={form.capacity}
              onChange={(e) => setForm((f) => ({ ...f, capacity: e.target.value }))}
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setAddOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.code || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </>
  );
}

function CoursesSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ code: "", title: "", creditHours: "3" });

  const coursesQuery = useQuery({
    queryKey: ["courses", accessToken],
    queryFn: () => listCourses(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createCourse(clientApiOrigin(), accessToken as string, {
        code: form.code,
        title: form.title,
        credit_hours: Number(form.creditHours),
      }),
    onSuccess: (course) => {
      showToast(`${course.code} created.`, "success");
      setDialogOpen(false);
      setForm({ code: "", title: "", creditHours: "3" });
      queryClient.invalidateQueries({ queryKey: ["courses"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not create this course.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteCourse(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Course deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["courses"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this course.", "error");
    },
  });

  const columns: DataTableColumn<Course>[] = [
    { key: "code", header: "Code", render: (c) => c.code },
    { key: "title", header: "Title", render: (c) => c.title },
    { key: "credits", header: "Credit hours", align: "right", render: (c) => c.credit_hours },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (c) => (
        <IconButton
          size="small"
          aria-label="Delete course"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(c.id)}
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
          Courses
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>

      <DataTable
        columns={columns}
        rows={coursesQuery.data}
        rowKey={(c) => c.id}
        isLoading={coursesQuery.isPending}
        error={coursesQuery.error as Error | null}
        onRetry={() => coursesQuery.refetch()}
        emptyMessage="No courses yet."
      />

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add course</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Code"
              placeholder="CS101"
              size="small"
              fullWidth
              value={form.code}
              onChange={(e) => setForm((f) => ({ ...f, code: e.target.value }))}
            />
            <TextField
              label="Title"
              placeholder="Programming Fundamentals"
              size="small"
              fullWidth
              value={form.title}
              onChange={(e) => setForm((f) => ({ ...f, title: e.target.value }))}
            />
            <TextField
              label="Credit hours"
              type="number"
              size="small"
              fullWidth
              value={form.creditHours}
              onChange={(e) => setForm((f) => ({ ...f, creditHours: e.target.value }))}
              helperText="Organisation-wide, with no prerequisite — department scoping and prerequisites aren't collected by this form yet."
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.code || !form.title || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}

function OfferingsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [courseId, setCourseId] = useState("");
  const [termId, setTermId] = useState("");
  const [sectionsFor, setSectionsFor] = useState<Offering | null>(null);

  const offeringsQuery = useQuery({
    queryKey: ["offerings", accessToken],
    queryFn: () => listOfferings(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });
  const coursesQuery = useQuery({
    queryKey: ["courses", accessToken],
    queryFn: () => listCourses(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });
  const yearsQuery = useQuery({
    queryKey: ["academic-years", accessToken],
    queryFn: () => listAcademicYears(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });
  const terms = yearsQuery.data?.flatMap((year) => year.terms) ?? [];

  const createMutation = useMutation({
    mutationFn: () =>
      createOffering(clientApiOrigin(), accessToken as string, { course_id: courseId, term_id: termId }),
    onSuccess: () => {
      showToast("Offering created.", "success");
      setDialogOpen(false);
      setCourseId("");
      setTermId("");
      queryClient.invalidateQueries({ queryKey: ["offerings"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not create this offering.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteOffering(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Offering deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["offerings"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this offering.", "error");
    },
  });

  const columns: DataTableColumn<Offering>[] = [
    { key: "course", header: "Course", render: (o) => `${o.course_code} — ${o.course_title}` },
    { key: "term", header: "Term", render: (o) => o.term_name },
    { key: "sections", header: "Sections", align: "right", render: (o) => o.section_count },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (o) => (
        <Stack direction="row" spacing={0.5} justifyContent="flex-end">
          <IconButton size="small" aria-label="Sections" onClick={() => setSectionsFor(o)}>
            <GroupsOutlinedIcon fontSize="small" />
          </IconButton>
          <IconButton
            size="small"
            aria-label="Delete offering"
            disabled={deleteMutation.isPending}
            onClick={() => deleteMutation.mutate(o.id)}
          >
            <DeleteOutlineIcon fontSize="small" />
          </IconButton>
        </Stack>
      ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          Course offerings
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>

      <DataTable
        columns={columns}
        rows={offeringsQuery.data}
        rowKey={(o) => o.id}
        isLoading={offeringsQuery.isPending}
        error={offeringsQuery.error as Error | null}
        onRetry={() => offeringsQuery.refetch()}
        emptyMessage="No offerings yet."
      />

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add offering</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              select
              label="Course"
              size="small"
              fullWidth
              value={courseId}
              onChange={(e) => setCourseId(e.target.value)}
              disabled={coursesQuery.isPending}
            >
              {coursesQuery.data?.map((course) => (
                <MenuItem key={course.id} value={course.id}>
                  {course.code} — {course.title}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              select
              label="Term"
              size="small"
              fullWidth
              value={termId}
              onChange={(e) => setTermId(e.target.value)}
              disabled={yearsQuery.isPending}
            >
              {terms.map((term) => (
                <MenuItem key={term.id} value={term.id}>
                  {term.name}
                </MenuItem>
              ))}
            </TextField>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!courseId || !termId || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>

      {sectionsFor ? <SectionsDialog offering={sectionsFor} onClose={() => setSectionsFor(null)} /> : null}
    </GlassCard>
  );
}

export default function OrganizationCoursesPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Courses
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Courses, the terms they&apos;re offered in, and each offering&apos;s class
          sections — the structure the timetable and enrollments build on.
        </Typography>
      </Stack>

      <CoursesSection />
      <OfferingsSection />
    </Stack>
  );
}
