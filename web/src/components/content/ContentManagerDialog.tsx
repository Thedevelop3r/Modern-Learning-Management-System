"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import IconButton from "@mui/material/IconButton";
import Checkbox from "@mui/material/Checkbox";
import FormControlLabel from "@mui/material/FormControlLabel";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createLesson, createModule, deleteLesson, deleteModule, listContent } from "@/lib/api/content";
import { ApiError } from "@/lib/api/http";
import type { LessonKind, ModuleWithLessons } from "@/lib/api/types";

function AddLessonDialog({
  moduleId,
  otherLessons,
  onClose,
}: {
  moduleId: string;
  otherLessons: { id: string; title: string }[];
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [title, setTitle] = useState("");
  const [kind, setKind] = useState<LessonKind>("text");
  const [body, setBody] = useState("");
  const [published, setPublished] = useState(true);
  const [availableFrom, setAvailableFrom] = useState("");
  const [prerequisiteId, setPrerequisiteId] = useState("");

  const createMutation = useMutation({
    mutationFn: () =>
      createLesson(clientApiOrigin(), accessToken as string, moduleId, {
        title,
        kind,
        body: kind === "file" ? undefined : body,
        published,
        available_from: availableFrom || undefined,
        prerequisite_lesson_id: prerequisiteId || undefined,
      }),
    onSuccess: () => {
      showToast("Lesson added.", "success");
      queryClient.invalidateQueries({ queryKey: ["content"] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this lesson.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Add lesson</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField
            label="Title"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            fullWidth
            size="small"
          />
          <TextField
            select
            label="Kind"
            value={kind}
            onChange={(e) => setKind(e.target.value as LessonKind)}
            size="small"
            helperText={kind === "file" ? "File uploads aren't supported from this console yet." : undefined}
          >
            <MenuItem value="text">Text</MenuItem>
            <MenuItem value="link">Link</MenuItem>
            <MenuItem value="file" disabled>
              File (not yet supported here)
            </MenuItem>
          </TextField>
          {kind !== "file" ? (
            <TextField
              label={kind === "link" ? "URL" : "Body"}
              value={body}
              onChange={(e) => setBody(e.target.value)}
              multiline={kind === "text"}
              minRows={kind === "text" ? 3 : undefined}
              fullWidth
              size="small"
            />
          ) : null}
          <TextField
            label="Available from"
            type="date"
            value={availableFrom}
            onChange={(e) => setAvailableFrom(e.target.value)}
            InputLabelProps={{ shrink: true }}
            helperText="Leave blank to make it available as soon as it's published."
            fullWidth
            size="small"
          />
          <TextField
            select
            label="Prerequisite lesson"
            value={prerequisiteId}
            onChange={(e) => setPrerequisiteId(e.target.value)}
            size="small"
            helperText="Must be completed before this lesson becomes available."
          >
            <MenuItem value="">None</MenuItem>
            {otherLessons.map((lesson) => (
              <MenuItem key={lesson.id} value={lesson.id}>
                {lesson.title}
              </MenuItem>
            ))}
          </TextField>
          <FormControlLabel
            control={<Checkbox checked={published} onChange={(e) => setPublished(e.target.checked)} />}
            label="Published"
          />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          disabled={!title || (kind !== "file" && !body) || createMutation.isPending}
          onClick={() => createMutation.mutate()}
        >
          Add
        </Button>
      </DialogActions>
    </Dialog>
  );
}

export default function ContentManagerDialog({
  sectionId,
  sectionLabel,
  onClose,
}: {
  sectionId: string;
  sectionLabel: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [moduleTitle, setModuleTitle] = useState("");
  const [addLessonTo, setAddLessonTo] = useState<string | null>(null);

  const contentQuery = useQuery({
    queryKey: ["content", sectionId, accessToken],
    queryFn: () => listContent(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken,
  });

  const createModuleMutation = useMutation({
    mutationFn: () => createModule(clientApiOrigin(), accessToken as string, sectionId, { title: moduleTitle }),
    onSuccess: () => {
      showToast("Module added.", "success");
      setModuleTitle("");
      queryClient.invalidateQueries({ queryKey: ["content", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this module.", "error");
    },
  });

  const deleteModuleMutation = useMutation({
    mutationFn: (id: string) => deleteModule(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Module deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["content", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this module.", "error");
    },
  });

  const deleteLessonMutation = useMutation({
    mutationFn: (id: string) => deleteLesson(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Lesson deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["content", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this lesson.", "error");
    },
  });

  const modules: ModuleWithLessons[] = contentQuery.data ?? [];

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{sectionLabel} — content</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          {contentQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Loading…
            </Typography>
          ) : null}
          {modules.length === 0 && !contentQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              No modules yet — add the first one below.
            </Typography>
          ) : null}
          {modules.map((module) => {
            const otherLessons = module.lessons.map((l) => ({ id: l.id, title: l.title }));
            return (
              <Stack key={module.id} spacing={1}>
                <Stack direction="row" alignItems="center" justifyContent="space-between">
                  <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                    {module.title}
                  </Typography>
                  <Stack direction="row" spacing={0.5}>
                    <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setAddLessonTo(module.id)}>
                      Lesson
                    </Button>
                    <IconButton
                      size="small"
                      aria-label="Delete module"
                      onClick={() => deleteModuleMutation.mutate(module.id)}
                    >
                      <DeleteOutlineOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Stack>
                </Stack>
                {module.lessons.length === 0 ? (
                  <Typography variant="body2" color="text.secondary" sx={{ pl: 1 }}>
                    No lessons yet.
                  </Typography>
                ) : (
                  module.lessons.map((lesson) => (
                    <Stack
                      key={lesson.id}
                      direction="row"
                      alignItems="center"
                      justifyContent="space-between"
                      sx={{ pl: 1 }}
                    >
                      <Stack direction="row" spacing={1} alignItems="center">
                        <Typography variant="body2">{lesson.title}</Typography>
                        <Chip size="small" label={lesson.kind} variant="outlined" />
                        {!lesson.published ? <Chip size="small" label="Unpublished" color="warning" /> : null}
                        {lesson.prerequisite_lesson_id ? (
                          <Chip size="small" label="Has prerequisite" variant="outlined" />
                        ) : null}
                      </Stack>
                      <IconButton
                        size="small"
                        aria-label="Delete lesson"
                        onClick={() => deleteLessonMutation.mutate(lesson.id)}
                      >
                        <DeleteOutlineOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Stack>
                  ))
                )}
                {addLessonTo === module.id ? (
                  <AddLessonDialog
                    moduleId={module.id}
                    otherLessons={otherLessons}
                    onClose={() => setAddLessonTo(null)}
                  />
                ) : null}
                <Divider />
              </Stack>
            );
          })}
          <Stack direction="row" spacing={1}>
            <TextField
              label="New module title"
              value={moduleTitle}
              onChange={(e) => setModuleTitle(e.target.value)}
              fullWidth
              size="small"
            />
            <Button
              variant="contained"
              disabled={!moduleTitle || createModuleMutation.isPending}
              onClick={() => createModuleMutation.mutate()}
            >
              Add
            </Button>
          </Stack>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}
