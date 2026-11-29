"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import LinearProgress from "@mui/material/LinearProgress";
import Chip from "@mui/material/Chip";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { closePoll, createPoll, listPolls, votePoll } from "@/lib/api/liveCollab";
import { ApiError } from "@/lib/api/http";
import type { Poll } from "@/lib/api/types";

function PollCard({ poll, isHost }: { poll: Poll; isHost: boolean }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const totalVotes = poll.options.reduce((sum, o) => sum + o.votes, 0);

  function refresh() {
    queryClient.invalidateQueries({ queryKey: ["live-polls", poll.session_id] });
  }

  const voteMutation = useMutation({
    mutationFn: (optionIndex: number) =>
      votePoll(clientApiOrigin(), accessToken as string, poll.id, { option_index: optionIndex }),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not record your vote.", "error");
    },
  });

  const closeMutation = useMutation({
    mutationFn: () => closePoll(clientApiOrigin(), accessToken as string, poll.id),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not close this poll.", "error");
    },
  });

  return (
    <GlassCard sx={{ p: 2 }}>
      <Stack spacing={1}>
        <Stack direction="row" justifyContent="space-between" alignItems="flex-start">
          <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
            {poll.question}
          </Typography>
          <Chip size="small" label={poll.is_open ? "Open" : "Closed"} variant="outlined" />
        </Stack>
        {poll.options.map((option, index) => {
          const pct = totalVotes > 0 ? Math.round((option.votes / totalVotes) * 100) : 0;
          return (
            <Stack key={option.text} spacing={0.5}>
              <Stack direction="row" justifyContent="space-between">
                <Typography variant="body2">
                  {option.text} {poll.my_vote === index ? "· your vote" : ""}
                </Typography>
                <Typography variant="caption" color="text.secondary">
                  {option.votes} ({pct}%)
                </Typography>
              </Stack>
              <Stack direction="row" spacing={1} alignItems="center">
                <LinearProgress variant="determinate" value={pct} sx={{ flex: 1, height: 6, borderRadius: 3 }} />
                {poll.is_open ? (
                  <Button
                    size="small"
                    variant={poll.my_vote === index ? "contained" : "outlined"}
                    disabled={voteMutation.isPending}
                    onClick={() => voteMutation.mutate(index)}
                  >
                    Vote
                  </Button>
                ) : null}
              </Stack>
            </Stack>
          );
        })}
        {isHost && poll.is_open ? (
          <Button
            size="small"
            sx={{ alignSelf: "flex-start" }}
            disabled={closeMutation.isPending}
            onClick={() => closeMutation.mutate()}
          >
            Close poll
          </Button>
        ) : null}
      </Stack>
    </GlassCard>
  );
}

function emptyOptions() {
  return ["", ""];
}

function NewPollForm({ sessionId }: { sessionId: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [question, setQuestion] = useState("");
  const [options, setOptions] = useState<string[]>(emptyOptions());

  const createMutation = useMutation({
    mutationFn: () =>
      createPoll(clientApiOrigin(), accessToken as string, sessionId, {
        question,
        options: options.map((o) => o.trim()).filter(Boolean),
      }),
    onSuccess: () => {
      setQuestion("");
      setOptions(emptyOptions());
      queryClient.invalidateQueries({ queryKey: ["live-polls", sessionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not open this poll.", "error");
    },
  });

  const validOptionCount = options.map((o) => o.trim()).filter(Boolean).length;

  return (
    <GlassCard sx={{ p: 2 }}>
      <Stack spacing={1.5}>
        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
          New poll
        </Typography>
        <TextField
          size="small"
          label="Question"
          value={question}
          onChange={(e) => setQuestion(e.target.value)}
        />
        {options.map((option, index) => (
          <Stack key={index} direction="row" spacing={1}>
            <TextField
              size="small"
              fullWidth
              label={`Option ${index + 1}`}
              value={option}
              onChange={(e) =>
                setOptions((prev) => prev.map((o, i) => (i === index ? e.target.value : o)))
              }
            />
            {options.length > 2 ? (
              <Button
                size="small"
                color="error"
                onClick={() => setOptions((prev) => prev.filter((_, i) => i !== index))}
              >
                <DeleteOutlineOutlinedIcon fontSize="small" />
              </Button>
            ) : null}
          </Stack>
        ))}
        <Stack direction="row" justifyContent="space-between">
          <Button
            size="small"
            startIcon={<AddOutlinedIcon />}
            disabled={options.length >= 20}
            onClick={() => setOptions((prev) => [...prev, ""])}
          >
            Add option
          </Button>
          <Button
            size="small"
            variant="contained"
            disabled={!question.trim() || validOptionCount < 2 || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Open poll
          </Button>
        </Stack>
      </Stack>
    </GlassCard>
  );
}

export default function PollsPanel({ sessionId, isHost }: { sessionId: string; isHost: boolean }) {
  const { accessToken } = useAuth();
  const pollsQuery = useQuery({
    queryKey: ["live-polls", sessionId, accessToken],
    queryFn: () => listPolls(clientApiOrigin(), accessToken as string, sessionId),
    enabled: !!accessToken,
    refetchInterval: 8_000,
  });

  const polls = pollsQuery.data ?? [];

  return (
    <Stack spacing={1.5}>
      {isHost ? <NewPollForm sessionId={sessionId} /> : null}
      {pollsQuery.isPending ? (
        <Typography variant="body2" color="text.secondary">
          Loading…
        </Typography>
      ) : polls.length === 0 ? (
        <Typography variant="body2" color="text.secondary">
          No polls yet.
        </Typography>
      ) : (
        polls.map((poll) => <PollCard key={poll.id} poll={poll} isHost={isHost} />)
      )}
    </Stack>
  );
}
