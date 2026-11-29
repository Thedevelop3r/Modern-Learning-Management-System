"use client";

import { useEffect, useRef, useState } from "react";
import Editor from "@monaco-editor/react";
import "@/lib/live/monacoSetup";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Box from "@mui/material/Box";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import PlayArrowOutlinedIcon from "@mui/icons-material/PlayArrowOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { getIdeDocument, runIdeDocument, saveIdeDocument } from "@/lib/api/liveIde";
import { ApiError } from "@/lib/api/http";
import type { IdeLanguage } from "@/lib/api/types";

const LANGUAGES: { value: IdeLanguage; label: string; monaco: string }[] = [
  { value: "python", label: "Python", monaco: "python" },
  // Monaco has no separate "c" grammar — "cpp" covers both, and is the
  // id actually bundled by next.config.ts's MonacoWebpackPlugin.
  { value: "c", label: "C", monaco: "cpp" },
  { value: "cpp", label: "C++", monaco: "cpp" },
  { value: "java", label: "Java", monaco: "java" },
];

const LANGUAGE_HINTS: Record<IdeLanguage, string> = {
  python: "",
  c: "",
  cpp: "",
  java: "Must declare `public class Main` — that's the entry point the runner looks for.",
};

const AUTOSAVE_DEBOUNCE_MS = 1_200;

/**
 * The live session's shared IDE (`live_ide.rs`): host/co-host edits and
 * runs code; everyone else watches view-only, polling the same document.
 * Running proxies to a self-hosted sandboxed executor (Piston) — never
 * run anywhere in this backend's own process.
 */
export default function IdePanel({ sessionId, isHost }: { sessionId: string; isHost: boolean }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  // `null` means "no local edit yet — show whatever the server has".
  // Once the host types, the local value takes over for good (hosts
  // don't poll at all — see `refetchInterval` below — so there's never
  // a later server value to reconcile against). Deriving it this way,
  // instead of copying the query's data into state via an effect, means
  // there's no "seed once" effect to get right or to risk cascading.
  const [localLanguage, setLocalLanguage] = useState<IdeLanguage | null>(null);
  const [localCode, setLocalCode] = useState<string | null>(null);
  const [localStdin, setLocalStdin] = useState<string | null>(null);
  const autosaveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const documentQuery = useQuery({
    queryKey: ["live-ide", sessionId, accessToken],
    queryFn: () => getIdeDocument(clientApiOrigin(), accessToken as string, sessionId),
    enabled: !!accessToken,
    // Viewers need this to feel "live"; a host editing locally would
    // otherwise have their own typing overwritten by a stale poll.
    refetchInterval: isHost ? false : 4_000,
  });

  const language = localLanguage ?? documentQuery.data?.language ?? "python";
  const code = localCode ?? documentQuery.data?.code ?? "";
  const stdin = localStdin ?? documentQuery.data?.stdin ?? "";

  const saveMutation = useMutation({
    mutationFn: (body: { language: IdeLanguage; code: string; stdin: string }) =>
      saveIdeDocument(clientApiOrigin(), accessToken as string, sessionId, body),
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save the code.", "error");
    },
  });

  const runMutation = useMutation({
    mutationFn: () => runIdeDocument(clientApiOrigin(), accessToken as string, sessionId, { language, code, stdin }),
    onSuccess: (doc) => queryClient.setQueryData(["live-ide", sessionId, accessToken], doc),
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not run this code.", "error");
    },
  });

  function scheduleAutosave(nextCode: string, nextStdin: string, nextLanguage: IdeLanguage) {
    if (autosaveTimer.current) clearTimeout(autosaveTimer.current);
    autosaveTimer.current = setTimeout(() => {
      saveMutation.mutate({ language: nextLanguage, code: nextCode, stdin: nextStdin });
    }, AUTOSAVE_DEBOUNCE_MS);
  }

  useEffect(() => {
    return () => {
      if (autosaveTimer.current) clearTimeout(autosaveTimer.current);
    };
  }, []);

  const doc = documentQuery.data;
  const viewerCode = isHost ? code : doc?.code ?? "";
  const viewerLanguage = isHost ? language : doc?.language ?? "python";
  const activeLanguage = LANGUAGES.find((l) => l.value === viewerLanguage) ?? LANGUAGES[0];

  if (documentQuery.isPending) {
    return (
      <Stack sx={{ py: 4, alignItems: "center" }}>
        <CircularProgress size={28} />
      </Stack>
    );
  }

  return (
    <Stack spacing={1.5}>
      <Stack direction="row" spacing={1.5} alignItems="center" flexWrap="wrap" gap={1}>
        {isHost ? (
          <TextField
            select
            size="small"
            label="Language"
            value={language}
            onChange={(e) => {
              const next = e.target.value as IdeLanguage;
              setLocalLanguage(next);
              scheduleAutosave(code, stdin, next);
            }}
            sx={{ minWidth: 140 }}
          >
            {LANGUAGES.map((l) => (
              <MenuItem key={l.value} value={l.value}>
                {l.label}
              </MenuItem>
            ))}
          </TextField>
        ) : (
          <Chip size="small" variant="outlined" label={activeLanguage.label} />
        )}
        {isHost ? (
          <Button
            variant="contained"
            size="small"
            startIcon={<PlayArrowOutlinedIcon fontSize="small" />}
            disabled={runMutation.isPending}
            onClick={() => runMutation.mutate()}
          >
            {runMutation.isPending ? "Running…" : "Run"}
          </Button>
        ) : null}
        {!isHost ? (
          <Typography variant="caption" color="text.secondary">
            View only — refreshes every few seconds.
          </Typography>
        ) : null}
      </Stack>

      {isHost && LANGUAGE_HINTS[language] ? (
        <Typography variant="caption" color="text.secondary">
          {LANGUAGE_HINTS[language]}
        </Typography>
      ) : null}

      <Editor
        height="320px"
        theme="vs-dark"
        language={activeLanguage.monaco}
        value={viewerCode}
        onChange={(value) => {
          if (!isHost) return;
          const next = value ?? "";
          setLocalCode(next);
          scheduleAutosave(next, stdin, language);
        }}
        options={{
          readOnly: !isHost,
          minimap: { enabled: false },
          fontSize: 13,
          scrollBeyondLastLine: false,
        }}
      />

      {isHost ? (
        <TextField
          size="small"
          fullWidth
          multiline
          minRows={1}
          maxRows={3}
          label="stdin (optional)"
          value={stdin}
          onChange={(e) => {
            setLocalStdin(e.target.value);
            scheduleAutosave(code, e.target.value, language);
          }}
        />
      ) : null}

      <Stack spacing={0.5}>
        <Stack direction="row" spacing={1} alignItems="center">
          <Typography variant="caption" sx={{ fontWeight: 700 }}>
            Output
          </Typography>
          {doc?.last_exit_code != null ? (
            <Chip
              size="small"
              label={`exit ${doc.last_exit_code}`}
              color={doc.last_exit_code === 0 ? "success" : "error"}
              variant="outlined"
            />
          ) : null}
        </Stack>
        <Box
          component="pre"
          sx={{
            m: 0,
            p: 1.5,
            minHeight: 80,
            maxHeight: 220,
            overflow: "auto",
            fontFamily: "ui-monospace, monospace",
            fontSize: 13,
            bgcolor: "#0b0d14",
            color: "#E2E8F0",
            borderRadius: 1,
            border: "1px solid rgba(255,255,255,0.12)",
            whiteSpace: "pre-wrap",
          }}
        >
          {doc?.last_stdout}
          {doc?.last_stderr ? <Box component="span" sx={{ color: "#F87171" }}>{doc.last_stderr}</Box> : null}
          {!doc?.last_stdout && !doc?.last_stderr ? (
            <Box component="span" sx={{ color: "text.secondary" }}>
              {doc?.last_run_at ? "(no output)" : "Nothing run yet."}
            </Box>
          ) : null}
        </Box>
      </Stack>
    </Stack>
  );
}
