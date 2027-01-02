"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  deleteLiveSessionRecording,
  getLiveSessionRecording,
} from "@/lib/api/liveSessions";
import { useToast } from "@/lib/toast/ToastContext";

export default function RecordingDialog({
  sessionId,
  sessionTitle,
  canDelete = false,
  onClose,
}: {
  sessionId: string;
  sessionTitle: string;
  canDelete?: boolean;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const query = useQuery({
    queryKey: ["live-recording", sessionId, accessToken],
    queryFn: () => getLiveSessionRecording(clientApiOrigin(), accessToken as string, sessionId),
    enabled: !!accessToken,
    retry: false,
  });

  const deleteMutation = useMutation({
    mutationFn: () =>
      deleteLiveSessionRecording(clientApiOrigin(), accessToken as string, sessionId),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["live-recording", sessionId] });
      showToast("Recording deleted.", "success");
      onClose();
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not delete recording.", "error");
    },
  });

  const rec = query.data;

  return (
    <Dialog open onClose={onClose} maxWidth="md" fullWidth>
      <DialogTitle>{sessionTitle} — Recording</DialogTitle>
      <DialogContent>
        {query.isLoading ? (
          <Stack sx={{ py: 4, alignItems: "center" }}>
            <CircularProgress size={24} />
          </Stack>
        ) : query.isError ? (
          <Typography variant="body2" color="text.secondary" sx={{ py: 2 }}>
            {query.error instanceof ApiError && query.error.status === 404
              ? "No recording has been created for this session yet."
              : "Could not load recording details."}
          </Typography>
        ) : rec ? (
          <Stack spacing={2} sx={{ mt: 1 }}>
            <Stack direction="row" spacing={1} alignItems="center">
              <Typography variant="body2" color="text.secondary">
                Status:
              </Typography>
              <Chip
                size="small"
                label={rec.status}
                color={
                  rec.status === "ready"
                    ? "success"
                    : rec.status === "failed"
                      ? "error"
                      : "info"
                }
              />
              {rec.duration_secs ? (
                <Typography variant="caption" color="text.secondary">
                  {Math.floor(rec.duration_secs / 60)}m {rec.duration_secs % 60}s
                </Typography>
              ) : null}
            </Stack>

            {rec.status === "ready" && rec.playback_url ? (
              <Box>
                <video
                  controls
                  playsInline
                  src={rec.playback_url}
                  style={{ width: "100%", borderRadius: 8, backgroundColor: "#000" }}
                />
              </Box>
            ) : rec.status === "failed" ? (
              <Typography variant="body2" color="error">
                {rec.error || "Recording failed."}
              </Typography>
            ) : (
              <Typography variant="body2" color="text.secondary">
                The recording is still processing. Refresh this dialog once the class finishes.
              </Typography>
            )}
          </Stack>
        ) : null}
      </DialogContent>
      <DialogActions>
        {canDelete && rec ? (
          <Button
            color="error"
            startIcon={<DeleteOutlineOutlinedIcon fontSize="small" />}
            disabled={deleteMutation.isPending}
            onClick={() => deleteMutation.mutate()}
          >
            {deleteMutation.isPending ? "Deleting…" : "Delete recording"}
          </Button>
        ) : null}
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}
