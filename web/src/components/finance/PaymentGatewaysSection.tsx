"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import FormControlLabel from "@mui/material/FormControlLabel";
import Stack from "@mui/material/Stack";
import Switch from "@mui/material/Switch";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import CheckCircleOutlineIcon from "@mui/icons-material/CheckCircleOutline";
import CancelOutlinedIcon from "@mui/icons-material/CancelOutlined";
import SettingsOutlinedIcon from "@mui/icons-material/SettingsOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  approvePaymentSubmission,
  listPaymentGateways,
  listPaymentSubmissions,
  rejectPaymentSubmission,
  upsertPaymentGateway,
  type PaymentGatewayConfig,
  type PaymentProvider,
  type PaymentSubmission,
} from "@/lib/api/finance";

const PROVIDERS: { key: PaymentProvider; label: string; description: string }[] = [
  { key: "stripe", label: "Stripe", description: "Global card and wallet checkout" },
  { key: "payfast", label: "PayFast", description: "Online card and local bank checkout" },
  { key: "jazzcash", label: "JazzCash", description: "Mobile wallet and OTC payments" },
  { key: "easypaisa", label: "EasyPaisa", description: "Mobile account and voucher payments" },
  {
    key: "bank_transfer",
    label: "Manual Bank Transfer",
    description: "Display bank account instructions and approve uploaded receipts",
  },
];

export default function PaymentGatewaysSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [editing, setEditing] = useState<PaymentProvider | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [publicKey, setPublicKey] = useState("");
  const [secretKey, setSecretKey] = useState("");
  const [webhookSecret, setWebhookSecret] = useState("");
  const [currency, setCurrency] = useState("USD");
  const [bankInstructions, setBankInstructions] = useState("");

  const gatewaysQuery = useQuery({
    queryKey: ["payment-gateways", accessToken],
    queryFn: () => listPaymentGateways(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const submissionsQuery = useQuery({
    queryKey: ["payment-submissions", accessToken],
    queryFn: () => listPaymentSubmissions(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const configuredByProvider = new Map<PaymentProvider, PaymentGatewayConfig>(
    (gatewaysQuery.data ?? []).map((g) => [g.provider, g]),
  );

  function openEdit(provider: PaymentProvider) {
    const existing = configuredByProvider.get(provider);
    setEditing(provider);
    setEnabled(existing?.enabled ?? false);
    setPublicKey(existing?.public_key ?? "");
    setSecretKey("");
    setWebhookSecret("");
    setCurrency(existing?.currency ?? "USD");
    setBankInstructions(existing?.bank_instructions ?? "");
  }

  const saveMutation = useMutation({
    mutationFn: () =>
      upsertPaymentGateway(clientApiOrigin(), accessToken as string, editing as PaymentProvider, {
        enabled,
        public_key: publicKey || undefined,
        secret_key: secretKey || undefined,
        webhook_secret: webhookSecret || undefined,
        currency: currency || "USD",
        bank_instructions: bankInstructions || undefined,
      }),
    onSuccess: () => {
      showToast("Payment gateway settings saved.", "success");
      setEditing(null);
      queryClient.invalidateQueries({ queryKey: ["payment-gateways"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not save gateway settings.", "error");
    },
  });

  const approveMutation = useMutation({
    mutationFn: (id: string) => approvePaymentSubmission(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Payment approved and invoice marked paid.", "success");
      queryClient.invalidateQueries({ queryKey: ["payment-submissions"] });
      queryClient.invalidateQueries({ queryKey: ["invoices"] });
      queryClient.invalidateQueries({ queryKey: ["defaulters"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not approve payment.", "error");
    },
  });

  const rejectMutation = useMutation({
    mutationFn: (id: string) => rejectPaymentSubmission(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Payment submission rejected.", "info");
      queryClient.invalidateQueries({ queryKey: ["payment-submissions"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not reject payment.", "error");
    },
  });

  const submissionColumns: DataTableColumn<PaymentSubmission>[] = [
    { key: "student", header: "Student", render: (s) => s.student_name },
    { key: "invoice", header: "Invoice", render: (s) => s.invoice_description },
    { key: "amount", header: "Amount", align: "right", render: (s) => s.invoice_amount.toFixed(2) },
    { key: "provider", header: "Method", render: (s) => s.provider.replace("_", " ") },
    { key: "reference", header: "Reference", render: (s) => s.reference },
    { key: "status", header: "Status", render: (s) => <StatusChip status={s.status} /> },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (s) =>
        s.status === "pending" ? (
          <Stack direction="row" spacing={0.5} justifyContent="flex-end">
            <Button
              size="small"
              color="success"
              startIcon={<CheckCircleOutlineIcon />}
              disabled={approveMutation.isPending}
              onClick={() => approveMutation.mutate(s.id)}
            >
              Approve
            </Button>
            <Button
              size="small"
              color="error"
              startIcon={<CancelOutlinedIcon />}
              disabled={rejectMutation.isPending}
              onClick={() => rejectMutation.mutate(s.id)}
            >
              Reject
            </Button>
          </Stack>
        ) : null,
    },
  ];

  return (
    <Stack spacing={3}>
      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Stack spacing={2}>
          <Stack>
            <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
              Payment gateways & bank transfer
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Enable online payment gateways or manual bank-transfer receipt verification for student
              and guardian fee payments.
            </Typography>
          </Stack>

          <Stack spacing={1.25}>
            {PROVIDERS.map((p) => {
              const cfg = configuredByProvider.get(p.key);
              return (
                <Stack
                  key={p.key}
                  direction={{ xs: "column", sm: "row" }}
                  spacing={1.5}
                  alignItems={{ xs: "flex-start", sm: "center" }}
                  justifyContent="space-between"
                  sx={{ p: 1.5, borderRadius: 1.5, border: "1px solid", borderColor: "divider" }}
                >
                  <Stack spacing={0.25}>
                    <Stack direction="row" spacing={1} alignItems="center">
                      <Typography variant="body2" sx={{ fontWeight: 600 }}>
                        {p.label}
                      </Typography>
                      <Chip
                        size="small"
                        label={cfg?.enabled ? `Enabled (${cfg.currency})` : "Disabled"}
                        color={cfg?.enabled ? "success" : "default"}
                        variant="outlined"
                      />
                    </Stack>
                    <Typography variant="caption" color="text.secondary">
                      {p.description}
                    </Typography>
                  </Stack>
                  <Button
                    size="small"
                    variant="outlined"
                    startIcon={<SettingsOutlinedIcon />}
                    onClick={() => openEdit(p.key)}
                  >
                    Configure
                  </Button>
                </Stack>
              );
            })}
          </Stack>
        </Stack>
      </GlassCard>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Payment receipts & submissions
        </Typography>
        <DataTable
          columns={submissionColumns}
          rows={submissionsQuery.data}
          rowKey={(s) => s.id}
          isLoading={submissionsQuery.isPending}
          error={submissionsQuery.error as Error | null}
          onRetry={() => submissionsQuery.refetch()}
          emptyMessage="No payment submissions yet."
        />
      </GlassCard>

      <Dialog open={editing !== null} onClose={() => setEditing(null)} maxWidth="sm" fullWidth>
        <DialogTitle>
          Configure {PROVIDERS.find((p) => p.key === editing)?.label ?? "Payment Gateway"}
        </DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <FormControlLabel
              control={<Switch checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />}
              label="Enable this payment method"
            />
            <TextField
              label="Currency"
              value={currency}
              onChange={(e) => setCurrency(e.target.value.toUpperCase())}
              helperText="3-letter ISO currency code (e.g. USD, PKR, GBP)"
              fullWidth
            />
            {editing !== "bank_transfer" ? (
              <>
                <TextField
                  label="Public key / Merchant ID"
                  value={publicKey}
                  onChange={(e) => setPublicKey(e.target.value)}
                  fullWidth
                />
                <TextField
                  label="Secret key / Integrity salt"
                  type="password"
                  value={secretKey}
                  onChange={(e) => setSecretKey(e.target.value)}
                  placeholder={
                    editing && configuredByProvider.get(editing)?.has_secret_key
                      ? "Leave blank to keep existing secret"
                      : "Enter secret key"
                  }
                  fullWidth
                />
                <TextField
                  label="Webhook signing secret (optional)"
                  type="password"
                  value={webhookSecret}
                  onChange={(e) => setWebhookSecret(e.target.value)}
                  placeholder={
                    editing && configuredByProvider.get(editing)?.has_webhook_secret
                      ? "Leave blank to keep existing secret"
                      : "Enter webhook secret"
                  }
                  fullWidth
                />
              </>
            ) : (
              <TextField
                label="Bank transfer instructions"
                value={bankInstructions}
                onChange={(e) => setBankInstructions(e.target.value)}
                multiline
                minRows={3}
                placeholder="Account title, IBAN / account number, branch code, and reference instructions."
                fullWidth
              />
            )}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setEditing(null)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={saveMutation.isPending}
            onClick={() => saveMutation.mutate()}
          >
            Save
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
