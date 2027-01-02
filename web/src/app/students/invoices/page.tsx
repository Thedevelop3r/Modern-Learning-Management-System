"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import Tab from "@mui/material/Tab";
import Tabs from "@mui/material/Tabs";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import PaymentOutlinedIcon from "@mui/icons-material/PaymentOutlined";
import OpenInNewOutlinedIcon from "@mui/icons-material/OpenInNewOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  createInvoiceCheckout,
  listActivePaymentGateways,
  myInvoices,
  submitInvoiceReceipt,
  type CheckoutResponse,
  type PaymentProvider,
} from "@/lib/api/finance";
import type { Invoice } from "@/lib/api/types";

function PayInvoiceDialog({ invoice, onClose }: { invoice: Invoice; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const gatewaysQuery = useQuery({
    queryKey: ["active-payment-gateways", accessToken],
    queryFn: () => listActivePaymentGateways(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const activeGateways = gatewaysQuery.data ?? [];
  const onlineGateways = activeGateways.filter((g) => g.provider !== "bank_transfer");
  const bankGateway = activeGateways.find((g) => g.provider === "bank_transfer");

  const [tab, setTab] = useState<"online" | "receipt">(
    onlineGateways.length > 0 ? "online" : "receipt",
  );
  const [provider, setProvider] = useState<PaymentProvider | "">("");
  const [checkoutResult, setCheckoutResult] = useState<CheckoutResponse | null>(null);
  const [reference, setReference] = useState("");
  const [receiptUrl, setReceiptUrl] = useState("");
  const [note, setNote] = useState("");

  const selectedProvider = (provider || onlineGateways[0]?.provider || "") as PaymentProvider | "";

  const checkoutMutation = useMutation({
    mutationFn: () =>
      createInvoiceCheckout(clientApiOrigin(), accessToken as string, invoice.id, {
        provider: selectedProvider as PaymentProvider,
        return_url: typeof window !== "undefined" ? window.location.href : undefined,
      }),
    onSuccess: (res) => {
      setCheckoutResult(res);
      showToast("Checkout session created.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not initiate checkout.", "error");
    },
  });

  const receiptMutation = useMutation({
    mutationFn: () =>
      submitInvoiceReceipt(clientApiOrigin(), accessToken as string, invoice.id, {
        reference: reference.trim(),
        receipt_url: receiptUrl.trim() || undefined,
        note: note.trim() || undefined,
      }),
    onSuccess: () => {
      showToast("Payment receipt submitted for finance review.", "success");
      queryClient.invalidateQueries({ queryKey: ["my-invoices"] });
      onClose();
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not submit receipt.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>Pay invoice — {invoice.description}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <Typography variant="body2" color="text.secondary">
            Amount due: <strong>{invoice.amount.toFixed(2)}</strong> · Due on {invoice.due_on}
          </Typography>

          <Tabs value={tab} onChange={(_, v) => setTab(v)} variant="fullWidth">
            <Tab label="Online gateway" value="online" disabled={onlineGateways.length === 0} />
            <Tab label="Bank transfer receipt" value="receipt" />
          </Tabs>

          {tab === "online" ? (
            onlineGateways.length === 0 ? (
              <Alert severity="info">
                No online payment gateways are currently enabled by your institution. Use the Bank
                transfer receipt tab to submit proof of payment.
              </Alert>
            ) : (
              <Stack spacing={2}>
                <TextField
                  select
                  label="Payment gateway"
                  size="small"
                  fullWidth
                  value={selectedProvider}
                  onChange={(e) => setProvider(e.target.value as PaymentProvider)}
                >
                  {onlineGateways.map((g) => (
                    <MenuItem key={g.provider} value={g.provider}>
                      {g.provider.toUpperCase()} ({g.currency})
                    </MenuItem>
                  ))}
                </TextField>

                {checkoutResult ? (
                  <Alert severity="success">
                    <Stack spacing={1}>
                      <Typography variant="body2">
                        Reference: <strong>{checkoutResult.reference}</strong>
                      </Typography>
                      {checkoutResult.checkout_url ? (
                        <Button
                          size="small"
                          variant="contained"
                          href={checkoutResult.checkout_url}
                          target="_blank"
                          rel="noopener noreferrer"
                          endIcon={<OpenInNewOutlinedIcon />}
                          sx={{ alignSelf: "flex-start" }}
                        >
                          Continue to payment page
                        </Button>
                      ) : null}
                    </Stack>
                  </Alert>
                ) : null}
              </Stack>
            )
          ) : (
            <Stack spacing={2}>
              {bankGateway?.bank_instructions ? (
                <Alert severity="info" sx={{ whiteSpace: "pre-line" }}>
                  {bankGateway.bank_instructions}
                </Alert>
              ) : null}
              <TextField
                label="Transaction / deposit reference"
                size="small"
                fullWidth
                required
                placeholder="e.g. TXN-2026-004819"
                value={reference}
                onChange={(e) => setReference(e.target.value)}
              />
              <TextField
                label="Receipt image or PDF URL (optional)"
                size="small"
                fullWidth
                placeholder="https://..."
                value={receiptUrl}
                onChange={(e) => setReceiptUrl(e.target.value)}
              />
              <TextField
                label="Notes for finance office (optional)"
                size="small"
                fullWidth
                multiline
                minRows={2}
                value={note}
                onChange={(e) => setNote(e.target.value)}
              />
            </Stack>
          )}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
        {tab === "online" ? (
          <Button
            variant="contained"
            disabled={!selectedProvider || checkoutMutation.isPending}
            onClick={() => checkoutMutation.mutate()}
          >
            Start checkout
          </Button>
        ) : (
          <Button
            variant="contained"
            disabled={!reference.trim() || receiptMutation.isPending}
            onClick={() => receiptMutation.mutate()}
          >
            Submit receipt
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}

export default function StudentInvoicesPage() {
  const { accessToken } = useAuth();
  const [payFor, setPayFor] = useState<Invoice | null>(null);

  const invoicesQuery = useQuery({
    queryKey: ["my-invoices", accessToken],
    queryFn: () => myInvoices(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<Invoice>[] = [
    { key: "description", header: "Description", render: (i) => i.description },
    { key: "amount", header: "Amount", render: (i) => i.amount.toFixed(2) },
    {
      key: "due",
      header: "Due",
      render: (i) => (
        <Stack direction="row" spacing={1} alignItems="center">
          <span>{i.due_on}</span>
          {i.overdue ? <Chip size="small" color="error" label="Overdue" /> : null}
        </Stack>
      ),
    },
    { key: "status", header: "Status", render: (i) => <StatusChip status={i.status} /> },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (i) =>
        i.status === "pending" ? (
          <Button
            size="small"
            variant="outlined"
            startIcon={<PaymentOutlinedIcon />}
            onClick={() => setPayFor(i)}
          >
            Pay / Receipt
          </Button>
        ) : null,
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Invoices
        </Typography>
        <Typography variant="body2" color="text.secondary">
          View your fee invoices, pay online via enabled gateways, or submit bank-transfer receipts
          for verification.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={invoicesQuery.data}
          rowKey={(i) => i.id}
          isLoading={invoicesQuery.isPending}
          error={invoicesQuery.error as Error | null}
          onRetry={() => invoicesQuery.refetch()}
          emptyMessage="No invoices yet."
        />
      </GlassCard>

      {payFor ? <PayInvoiceDialog invoice={payFor} onClose={() => setPayFor(null)} /> : null}
    </Stack>
  );
}
