"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import CheckCircleOutlinedIcon from "@mui/icons-material/CheckCircleOutlined";
import OpenInNewOutlinedIcon from "@mui/icons-material/OpenInNewOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { completeLesson, listContent } from "@/lib/api/content";
import { ApiError } from "@/lib/api/http";
import type { Lesson } from "@/lib/api/types";

function LessonRow({ lesson, sectionId }: { lesson: Lesson; sectionId: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const completeMutation = useMutation({
    mutationFn: () => completeLesson(clientApiOrigin(), accessToken as string, lesson.id),
    onSuccess: () => {
      showToast("Marked complete.", "success");
      queryClient.invalidateQueries({ queryKey: ["content", sectionId] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not mark this lesson complete.",
        "error",
      );
    },
  });

  return (
    <Stack spacing={0.5} sx={{ py: 1 }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Stack direction="row" spacing={1} alignItems="center">
          <Typography variant="subtitle2">{lesson.title}</Typography>
          <Chip size="small" label={lesson.kind} variant="outlined" />
        </Stack>
        {lesson.completed ? (
          <Chip size="small" color="success" icon={<CheckCircleOutlinedIcon />} label="Completed" />
        ) : (
          <Button size="small" disabled={completeMutation.isPending} onClick={() => completeMutation.mutate()}>
            Mark complete
          </Button>
        )}
      </Stack>
      {lesson.kind === "text" ? (
        <Typography variant="body2" color="text.secondary" sx={{ whiteSpace: "pre-wrap" }}>
          {lesson.body}
        </Typography>
      ) : null}
      {lesson.kind === "link" && lesson.body ? (
        <Button
          size="small"
          href={lesson.body}
          target="_blank"
          rel="noopener noreferrer"
          startIcon={<OpenInNewOutlinedIcon />}
          sx={{ alignSelf: "flex-start" }}
        >
          Open link
        </Button>
      ) : null}
      {lesson.kind === "file" ? (
        <Typography variant="body2" color="text.secondary">
          File download isn&apos;t supported from this preview yet.
        </Typography>
      ) : null}
    </Stack>
  );
}

export default function LessonViewerDialog({
  sectionId,
  sectionLabel,
  onClose,
}: {
  sectionId: string;
  sectionLabel: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();

  const contentQuery = useQuery({
    queryKey: ["content", sectionId, accessToken],
    queryFn: () => listContent(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken,
  });

  const modules = contentQuery.data ?? [];

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{sectionLabel} — lessons</DialogTitle>
      <DialogContent>
        <Stack spacing={1}>
          {contentQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Loading…
            </Typography>
          ) : null}
          {modules.length === 0 && !contentQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              No lessons have been published for this class yet.
            </Typography>
          ) : null}
          {modules.map((module, index) => (
            <Stack key={module.id} spacing={0.5}>
              {index > 0 ? <Divider sx={{ my: 1 }} /> : null}
              <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                {module.title}
              </Typography>
              {module.lessons.length === 0 ? (
                <Typography variant="body2" color="text.secondary">
                  Nothing available in this module yet.
                </Typography>
              ) : (
                module.lessons.map((lesson) => (
                  <LessonRow key={lesson.id} lesson={lesson} sectionId={sectionId} />
                ))
              )}
            </Stack>
          ))}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}
