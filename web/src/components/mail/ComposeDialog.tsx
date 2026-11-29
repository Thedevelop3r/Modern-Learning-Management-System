"use client";

import { useState } from "react";
import Alert from "@mui/material/Alert";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import useMediaQuery from "@mui/material/useMediaQuery";
import { useTheme } from "@mui/material/styles";
import { ApiError } from "@/lib/api/http";
import { parseAddresses, type MailDraft, type MailSendResult } from "./types";

export type ComposeInitial = {
  title: string;
  to: string[];
  cc?: string[];
  subject: string;
  body: string;
  in_reply_to?: string | null;
  /** Continuing a saved draft. */
  draft_id?: string | null;
};

type ComposeDialogProps = {
  initial: ComposeInitial;
  onClose: () => void;
  onSend: (draft: MailDraft) => Promise<MailSendResult>;
  /** Called after a send, with each recipient's outcome. */
  onSent: (result: MailSendResult) => void;
  /** Offers "Save draft" when given. */
  onSaveDraft?: (draft: MailDraft) => Promise<{ id: string }>;
  onSaved?: () => void;
  showCc?: boolean;
};

/** Writing a new message, reply, forward or draft. Plain text only. */
export default function ComposeDialog({
  initial,
  onClose,
  onSend,
  onSent,
  onSaveDraft,
  onSaved,
  showCc,
}: ComposeDialogProps) {
  const theme = useTheme();
  const fullScreen = useMediaQuery(theme.breakpoints.down("sm"));
  const [to, setTo] = useState(initial.to.join(", "));
  const [cc, setCc] = useState((initial.cc ?? []).join(", "));
  const [subject, setSubject] = useState(initial.subject);
  const [body, setBody] = useState(initial.body);
  const [draftId, setDraftId] = useState(initial.draft_id ?? null);
  const [busy, setBusy] = useState<"send" | "save" | null>(null);
  const [error, setError] = useState<string | null>(null);

  const recipients = parseAddresses(to);
  const draft = (): MailDraft => ({
    to: recipients,
    cc: showCc ? parseAddresses(cc) : undefined,
    subject: subject.trim(),
    body,
    in_reply_to: initial.in_reply_to ?? null,
    draft_id: draftId,
  });

  async function handleSend() {
    setError(null);
    setBusy("send");
    try {
      onSent(await onSend(draft()));
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't send. Try again in a moment.");
      setBusy(null);
    }
  }

  async function handleSave() {
    if (!onSaveDraft) return;
    setError(null);
    setBusy("save");
    try {
      const saved = await onSaveDraft(draft());
      setDraftId(saved.id);
      onSaved?.();
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't save the draft.");
      setBusy(null);
    }
  }

  return (
    <Dialog open onClose={busy ? undefined : onClose} fullWidth maxWidth="md" fullScreen={fullScreen}>
      <DialogTitle>{initial.title}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ pt: 1 }}>
          <TextField
            label="To"
            value={to}
            onChange={(e) => setTo(e.target.value)}
            fullWidth
            autoFocus={initial.to.length === 0}
            helperText="Separate addresses with commas"
            disabled={busy !== null}
          />
          {showCc ? (
            <TextField label="Cc" value={cc} onChange={(e) => setCc(e.target.value)} fullWidth disabled={busy !== null} />
          ) : null}
          <TextField
            label="Subject"
            value={subject}
            onChange={(e) => setSubject(e.target.value)}
            fullWidth
            slotProps={{ htmlInput: { maxLength: 200 } }}
            disabled={busy !== null}
          />
          <TextField
            label="Message"
            value={body}
            onChange={(e) => setBody(e.target.value)}
            fullWidth
            multiline
            minRows={8}
            maxRows={20}
            autoFocus={initial.to.length > 0}
            slotProps={{ htmlInput: { maxLength: 50000 } }}
            disabled={busy !== null}
          />
          {error ? <Alert severity="error">{error}</Alert> : null}
        </Stack>
      </DialogContent>
      <DialogActions sx={{ px: 3, pb: 2 }}>
        <Button onClick={onClose} disabled={busy !== null}>
          {onSaveDraft ? "Close" : "Discard"}
        </Button>
        {onSaveDraft ? (
          <Button onClick={() => void handleSave()} disabled={busy !== null}>
            {busy === "save" ? <CircularProgress size={20} /> : "Save draft"}
          </Button>
        ) : null}
        <Button variant="contained" onClick={() => void handleSend()} disabled={busy !== null || recipients.length === 0}>
          {busy === "send" ? <CircularProgress size={20} sx={{ color: "#fff" }} /> : "Send"}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
