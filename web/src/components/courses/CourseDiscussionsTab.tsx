"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Divider from "@mui/material/Divider";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import CheckCircleOutlineIcon from "@mui/icons-material/CheckCircleOutline";
import ForumOutlinedIcon from "@mui/icons-material/ForumOutlined";
import SendOutlinedIcon from "@mui/icons-material/SendOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  createDiscussion,
  createDiscussionReply,
  listDiscussionReplies,
  listDiscussions,
  type DiscussionThread,
} from "@/lib/api/discussions";

function ThreadReplies({ thread }: { thread: DiscussionThread }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [replyBody, setReplyBody] = useState("");

  const repliesQuery = useQuery({
    queryKey: ["discussion-replies", thread.id, accessToken],
    queryFn: () => listDiscussionReplies(clientApiOrigin(), accessToken as string, thread.id),
    enabled: !!accessToken,
  });

  const replyMutation = useMutation({
    mutationFn: () =>
      createDiscussionReply(clientApiOrigin(), accessToken as string, thread.id, {
        body: replyBody.trim(),
      }),
    onSuccess: () => {
      setReplyBody("");
      queryClient.invalidateQueries({ queryKey: ["discussion-replies", thread.id] });
      queryClient.invalidateQueries({ queryKey: ["section-discussions", thread.section_id] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not post reply.", "error");
    },
  });

  return (
    <Stack spacing={1.5} sx={{ mt: 1.5, pt: 1.5, borderTop: "1px solid", borderColor: "divider" }}>
      {repliesQuery.isPending ? (
        <CircularProgress size={18} />
      ) : (repliesQuery.data ?? []).length === 0 ? (
        <Typography variant="caption" color="text.secondary">
          No replies yet. Be the first to answer!
        </Typography>
      ) : (
        (repliesQuery.data ?? []).map((r) => (
          <Box
            key={r.id}
            sx={{
              p: 1.25,
              borderRadius: 1,
              bgcolor: r.endorsed ? "action.selected" : "action.hover",
            }}
          >
            <Stack direction="row" spacing={1} alignItems="center" justifyContent="space-between">
              <Typography variant="caption" sx={{ fontWeight: 700 }}>
                {r.author_name} · {r.created_at.slice(0, 10)}
              </Typography>
              {r.endorsed ? (
                <Chip
                  size="small"
                  color="success"
                  icon={<CheckCircleOutlineIcon fontSize="small" />}
                  label="Instructor endorsed"
                />
              ) : null}
            </Stack>
            <Typography variant="body2" sx={{ mt: 0.5, whiteSpace: "pre-line" }}>
              {r.body}
            </Typography>
          </Box>
        ))
      )}

      <Stack direction="row" spacing={1}>
        <TextField
          size="small"
          fullWidth
          placeholder="Write a reply…"
          value={replyBody}
          onChange={(e) => setReplyBody(e.target.value)}
        />
        <Button
          size="small"
          variant="outlined"
          endIcon={<SendOutlinedIcon />}
          disabled={!replyBody.trim() || replyMutation.isPending}
          onClick={() => replyMutation.mutate()}
        >
          Reply
        </Button>
      </Stack>
    </Stack>
  );
}

export default function CourseDiscussionsTab({ sectionId }: { sectionId: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [expandedId, setExpandedId] = useState<string | null>(null);

  const discussionsQuery = useQuery({
    queryKey: ["section-discussions", sectionId, accessToken],
    queryFn: () => listDiscussions(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken && !!sectionId,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createDiscussion(clientApiOrigin(), accessToken as string, sectionId, {
        title: title.trim(),
        body: body.trim(),
      }),
    onSuccess: () => {
      showToast("Question posted to course Q&A.", "success");
      setTitle("");
      setBody("");
      queryClient.invalidateQueries({ queryKey: ["section-discussions", sectionId] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not post question.", "error");
    },
  });

  const threads = discussionsQuery.data ?? [];

  return (
    <Stack spacing={3}>
      <Stack spacing={1.5}>
        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
          Ask a question
        </Typography>
        <TextField
          size="small"
          label="Question title"
          fullWidth
          placeholder="e.g. How does recursion base case work in Lab 3?"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
        />
        <TextField
          size="small"
          label="Details"
          multiline
          minRows={2}
          fullWidth
          placeholder="Share context or what you have tried so far…"
          value={body}
          onChange={(e) => setBody(e.target.value)}
        />
        <Stack direction="row" justifyContent="flex-end">
          <Button
            size="small"
            variant="contained"
            startIcon={<ForumOutlinedIcon />}
            disabled={!title.trim() || !body.trim() || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Post question
          </Button>
        </Stack>
      </Stack>

      <Divider />

      {discussionsQuery.isPending ? (
        <Box sx={{ display: "grid", placeItems: "center", py: 3 }}>
          <CircularProgress size={22} />
        </Box>
      ) : threads.length === 0 ? (
        <Typography variant="body2" color="text.secondary">
          No questions posted in this section yet.
        </Typography>
      ) : (
        <Stack spacing={1.5}>
          {threads.map((t) => {
            const expanded = expandedId === t.id;
            return (
              <Box
                key={t.id}
                sx={{ p: 1.75, borderRadius: 1.5, border: "1px solid", borderColor: "divider" }}
              >
                <Stack
                  direction="row"
                  spacing={1}
                  alignItems="center"
                  justifyContent="space-between"
                >
                  <Stack spacing={0.25}>
                    <Stack direction="row" spacing={1} alignItems="center">
                      <Typography variant="body2" sx={{ fontWeight: 700 }}>
                        {t.title}
                      </Typography>
                      {t.resolved ? (
                        <Chip size="small" color="success" label="Resolved" variant="outlined" />
                      ) : null}
                    </Stack>
                    <Typography variant="caption" color="text.secondary">
                      Asked by {t.author_name} on {t.created_at.slice(0, 10)} · {t.reply_count}{" "}
                      repl{t.reply_count === 1 ? "y" : "ies"}
                    </Typography>
                  </Stack>
                  <Button
                    size="small"
                    variant="text"
                    onClick={() => setExpandedId(expanded ? null : t.id)}
                  >
                    {expanded ? "Hide replies" : "View replies"}
                  </Button>
                </Stack>
                <Typography variant="body2" color="text.secondary" sx={{ mt: 1, whiteSpace: "pre-line" }}>
                  {t.body}
                </Typography>
                {expanded ? <ThreadReplies thread={t} /> : null}
              </Box>
            );
          })}
        </Stack>
      )}
    </Stack>
  );
}
