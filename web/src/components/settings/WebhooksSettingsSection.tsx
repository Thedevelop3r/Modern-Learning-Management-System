"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import FormControlLabel from "@mui/material/FormControlLabel";
import FormGroup from "@mui/material/FormGroup";
import IconButton from "@mui/material/IconButton";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Tooltip from "@mui/material/Tooltip";
import Typography from "@mui/material/Typography";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import ContentCopyOutlinedIcon from "@mui/icons-material/ContentCopyOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import HistoryOutlinedIcon from "@mui/icons-material/HistoryOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  WEBHOOK_EVENTS,
  createWebhook,
  deleteWebhook,
  listWebhookDeliveries,
  listWebhooks,
  type CreatedWebhook,
  type WebhookEndpoint,
} from "@/lib/api/webhooks";
import { useToast } from "@/lib/toast/ToastContext";

export default function WebhooksSettingsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [createOpen, setCreateOpen] = useState(false);
  const [url, setUrl] = useState("");
  const [selectedEvents, setSelectedEvents] = useState<string[]>([...WEBHOOK_EVENTS]);
  const [createdSecret, setCreatedSecret] = useState<CreatedWebhook | null>(null);
  const [deliveriesFor, setDeliveriesFor] = useState<WebhookEndpoint | null>(null);

  const query = useQuery({
    queryKey: ["webhooks", accessToken],
    queryFn: () => listWebhooks(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const deliveriesQuery = useQuery({
    queryKey: ["webhook-deliveries", deliveriesFor?.id, accessToken],
    queryFn: () =>
      listWebhookDeliveries(clientApiOrigin(), accessToken as string, deliveriesFor!.id),
    enabled: !!accessToken && !!deliveriesFor,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createWebhook(clientApiOrigin(), accessToken as string, {
        url: url.trim(),
        events: selectedEvents,
      }),
    onSuccess: (created) => {
      queryClient.invalidateQueries({ queryKey: ["webhooks"] });
      setCreateOpen(false);
      setUrl("");
      setCreatedSecret(created);
      showToast("Webhook endpoint created.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not create webhook.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteWebhook(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["webhooks"] });
      showToast("Webhook deleted.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not delete webhook.", "error");
    },
  });

  function toggleEvent(event: string) {
    setSelectedEvents((prev) =>
      prev.includes(event) ? prev.filter((item) => item !== event) : [...prev, event],
    );
  }

  return (
    <GlassCard sx={{ p: 3 }}>
      <Stack spacing={2}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1}>
          <Stack spacing={0.25}>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Outgoing webhooks
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Receive HMAC-SHA256 signed HTTP notifications when key events happen in your
              organisation.
            </Typography>
          </Stack>
          <Button
            variant="contained"
            size="small"
            startIcon={<AddOutlinedIcon />}
            onClick={() => setCreateOpen(true)}
          >
            Add endpoint
          </Button>
        </Stack>

        {query.isLoading ? (
          <Stack sx={{ py: 3, alignItems: "center" }}>
            <CircularProgress size={24} />
          </Stack>
        ) : (query.data?.length ?? 0) === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No webhook endpoints configured yet.
          </Typography>
        ) : (
          <Stack spacing={1.5}>
            {query.data?.map((endpoint) => (
              <Box
                key={endpoint.id}
                sx={{
                  p: 2,
                  borderRadius: 2,
                  border: "1px solid",
                  borderColor: "divider",
                }}
              >
                <Stack
                  direction={{ xs: "column", sm: "row" }}
                  justifyContent="space-between"
                  alignItems={{ xs: "flex-start", sm: "center" }}
                  spacing={1}
                >
                  <Stack spacing={0.75} sx={{ minWidth: 0 }}>
                    <Typography variant="subtitle2" sx={{ fontWeight: 600, wordBreak: "break-all" }}>
                      {endpoint.url}
                    </Typography>
                    <Stack direction="row" spacing={0.75} flexWrap="wrap" useFlexGap>
                      {endpoint.events.map((ev) => (
                        <Chip key={ev} label={ev} size="small" variant="outlined" />
                      ))}
                    </Stack>
                  </Stack>
                  <Stack direction="row" spacing={0.5}>
                    <Tooltip title="Recent deliveries">
                      <IconButton
                        size="small"
                        aria-label="View deliveries"
                        onClick={() => setDeliveriesFor(endpoint)}
                      >
                        <HistoryOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                    <Tooltip title="Delete webhook">
                      <IconButton
                        size="small"
                        color="error"
                        aria-label="Delete webhook"
                        disabled={deleteMutation.isPending}
                        onClick={() => deleteMutation.mutate(endpoint.id)}
                      >
                        <DeleteOutlineOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  </Stack>
                </Stack>
              </Box>
            ))}
          </Stack>
        )}
      </Stack>

      <Dialog open={createOpen} onClose={() => setCreateOpen(false)} maxWidth="sm" fullWidth>
        <DialogTitle>Add webhook endpoint</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Endpoint URL"
              placeholder="https://example.org/webhooks/mlms"
              size="small"
              fullWidth
              value={url}
              onChange={(e) => setUrl(e.target.value)}
            />
            <Stack>
              <Typography variant="subtitle2" sx={{ mb: 0.5 }}>
                Subscribed events
              </Typography>
              <FormGroup>
                {WEBHOOK_EVENTS.map((ev) => (
                  <FormControlLabel
                    key={ev}
                    control={
                      <Checkbox
                        size="small"
                        checked={selectedEvents.includes(ev)}
                        onChange={() => toggleEvent(ev)}
                      />
                    }
                    label={ev}
                  />
                ))}
              </FormGroup>
            </Stack>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setCreateOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={createMutation.isPending || !url.trim() || selectedEvents.length === 0}
            onClick={() => createMutation.mutate()}
          >
            {createMutation.isPending ? "Creating…" : "Create"}
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog open={!!createdSecret} onClose={() => setCreatedSecret(null)} maxWidth="sm" fullWidth>
        <DialogTitle>Webhook signing secret</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <Typography variant="body2" color="text.secondary">
              Copy this signing secret now. It is shown only once and is used to verify the{" "}
              <code>X-MLMS-Signature</code> header on incoming deliveries.
            </Typography>
            <Stack direction="row" spacing={1} alignItems="center">
              <TextField
                size="small"
                fullWidth
                value={createdSecret?.secret ?? ""}
                InputProps={{ readOnly: true }}
              />
              <IconButton
                aria-label="Copy secret"
                onClick={() => {
                  if (createdSecret?.secret) {
                    void navigator.clipboard.writeText(createdSecret.secret);
                    showToast("Signing secret copied.", "success");
                  }
                }}
              >
                <ContentCopyOutlinedIcon fontSize="small" />
              </IconButton>
            </Stack>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button variant="contained" onClick={() => setCreatedSecret(null)}>
            Done
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog open={!!deliveriesFor} onClose={() => setDeliveriesFor(null)} maxWidth="md" fullWidth>
        <DialogTitle>Recent deliveries</DialogTitle>
        <DialogContent>
          {deliveriesQuery.isLoading ? (
            <Stack sx={{ py: 3, alignItems: "center" }}>
              <CircularProgress size={24} />
            </Stack>
          ) : (deliveriesQuery.data?.length ?? 0) === 0 ? (
            <Typography variant="body2" color="text.secondary" sx={{ py: 2 }}>
              No deliveries recorded for this endpoint yet.
            </Typography>
          ) : (
            <Stack spacing={1} sx={{ mt: 1 }}>
              {deliveriesQuery.data?.map((d) => (
                <Box
                  key={d.id}
                  sx={{ p: 1.5, borderRadius: 1.5, border: "1px solid", borderColor: "divider" }}
                >
                  <Stack direction="row" justifyContent="space-between" alignItems="center" gap={1}>
                    <Stack direction="row" spacing={1} alignItems="center">
                      <Chip
                        size="small"
                        color={d.succeeded ? "success" : "error"}
                        label={d.status_code ?? (d.succeeded ? "OK" : "ERR")}
                      />
                      <Typography variant="body2" sx={{ fontWeight: 600 }}>
                        {d.event_type}
                      </Typography>
                      <Typography variant="caption" color="text.secondary">
                        attempt #{d.attempt}
                      </Typography>
                    </Stack>
                    <Typography variant="caption" color="text.secondary">
                      {d.delivered_at}
                    </Typography>
                  </Stack>
                  {d.error ? (
                    <Typography variant="caption" color="error" sx={{ display: "block", mt: 0.5 }}>
                      {d.error}
                    </Typography>
                  ) : null}
                </Box>
              ))}
            </Stack>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDeliveriesFor(null)}>Close</Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}
