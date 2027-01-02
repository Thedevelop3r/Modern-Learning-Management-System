"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import Chip from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import Divider from "@mui/material/Divider";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import VerifiedOutlinedIcon from "@mui/icons-material/VerifiedOutlined";
import StarOutlinedIcon from "@mui/icons-material/StarOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import LtiToolsSection from "@/components/settings/LtiToolsSection";
import MessagingChannelsSection from "@/components/settings/MessagingChannelsSection";
import OidcSettingsSection from "@/components/settings/OidcSettingsSection";
import RetentionAndExportSection from "@/components/settings/RetentionAndExportSection";
import RolesSettingsSection from "@/components/settings/RolesSettingsSection";
import SystemHealthSection from "@/components/settings/SystemHealthSection";
import TwoFactorSettingsSection from "@/components/settings/TwoFactorSettingsSection";
import WebhooksSettingsSection from "@/components/settings/WebhooksSettingsSection";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { addDomain, deleteDomain, listDomains, updateDomain, verifyDomain } from "@/lib/api/domains";
import { addMailDomain, deleteMailDomain, getMailDomain, verifyMailDomain } from "@/lib/api/mailDomains";
import { ApiError } from "@/lib/api/http";
import type { CustomDomain, MailDomain } from "@/lib/api/types";

function DnsRecordsList({
  records,
}: {
  records: { type: string; name: string; value: string }[];
}) {
  return (
    <Stack spacing={1}>
      {records.map((record, index) => (
        <Stack
          key={`${record.type}-${record.name}-${index}`}
          direction="row"
          spacing={1.5}
          sx={{ fontFamily: "monospace", fontSize: 13 }}
        >
          <Chip size="small" label={record.type} sx={{ minWidth: 60 }} />
          <Typography variant="body2" sx={{ fontFamily: "monospace", wordBreak: "break-all" }}>
            {record.name} → {record.value}
          </Typography>
        </Stack>
      ))}
    </Stack>
  );
}

function AddDomainDialog({ onClose }: { onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [hostname, setHostname] = useState("");

  const mutation = useMutation({
    mutationFn: () => addDomain(clientApiOrigin(), accessToken as string, { hostname }),
    onSuccess: () => {
      showToast("Domain added — publish its DNS records, then verify it.", "success");
      queryClient.invalidateQueries({ queryKey: ["domains"] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this domain.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Add a custom domain</DialogTitle>
      <DialogContent>
        <TextField
          label="Hostname"
          placeholder="lms.hps.edu.pk"
          size="small"
          fullWidth
          autoFocus
          sx={{ mt: 1 }}
          value={hostname}
          onChange={(e) => setHostname(e.target.value)}
        />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={!hostname.trim() || mutation.isPending} onClick={() => mutation.mutate()}>
          Add
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function CustomDomainsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [adding, setAdding] = useState(false);
  const [expanded, setExpanded] = useState<string | null>(null);

  const domainsQuery = useQuery({
    queryKey: ["domains", accessToken],
    queryFn: () => listDomains(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  function refresh() {
    queryClient.invalidateQueries({ queryKey: ["domains"] });
  }

  const verifyMutation = useMutation({
    mutationFn: (hostname: string) => verifyDomain(clientApiOrigin(), accessToken as string, hostname),
    onSuccess: (domain) => {
      showToast(
        domain.status === "active" ? `${domain.hostname} verified.` : "Verification failed — check the DNS records below.",
        domain.status === "active" ? "success" : "error",
      );
      refresh();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not verify this domain.", "error");
    },
  });

  const primaryMutation = useMutation({
    mutationFn: (hostname: string) => updateDomain(clientApiOrigin(), accessToken as string, hostname, { is_primary: true }),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not set this as primary.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (hostname: string) => deleteDomain(clientApiOrigin(), accessToken as string, hostname),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not remove this domain.", "error");
    },
  });

  const columns: DataTableColumn<CustomDomain>[] = [
    {
      key: "hostname",
      header: "Hostname",
      render: (d) => (
        <Stack direction="row" spacing={1} alignItems="center">
          <Typography variant="body2">{d.hostname}</Typography>
          {d.is_primary ? <Chip size="small" label="primary" variant="outlined" /> : null}
        </Stack>
      ),
    },
    { key: "status", header: "Status", render: (d) => <StatusChip status={d.status} /> },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (d) => (
        <Stack direction="row" spacing={0.5} justifyContent="flex-end">
          <Button size="small" onClick={() => setExpanded(expanded === d.hostname ? null : d.hostname)}>
            DNS records
          </Button>
          {d.status !== "active" ? (
            <Button
              size="small"
              startIcon={<VerifiedOutlinedIcon fontSize="small" />}
              disabled={verifyMutation.isPending}
              onClick={() => verifyMutation.mutate(d.hostname)}
            >
              Verify
            </Button>
          ) : !d.is_primary ? (
            <Button
              size="small"
              startIcon={<StarOutlinedIcon fontSize="small" />}
              disabled={primaryMutation.isPending}
              onClick={() => primaryMutation.mutate(d.hostname)}
            >
              Make primary
            </Button>
          ) : null}
          <Button
            size="small"
            color="error"
            startIcon={<DeleteOutlineOutlinedIcon fontSize="small" />}
            disabled={deleteMutation.isPending}
            onClick={() => deleteMutation.mutate(d.hostname)}
          >
            Remove
          </Button>
        </Stack>
      ),
    },
  ];

  const expandedDomain = (domainsQuery.data ?? []).find((d) => d.hostname === expanded);

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2}>
        <Stack direction="row" alignItems="center" justifyContent="space-between">
          <Stack>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Custom domains
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Serve your console at your own hostname instead of the platform&apos;s.
            </Typography>
          </Stack>
          <Button variant="outlined" startIcon={<AddOutlinedIcon />} onClick={() => setAdding(true)}>
            Add domain
          </Button>
        </Stack>

        <DataTable
          columns={columns}
          rows={domainsQuery.data}
          rowKey={(d) => d.hostname}
          isLoading={domainsQuery.isPending}
          error={domainsQuery.error as Error | null}
          onRetry={() => domainsQuery.refetch()}
          emptyMessage="No custom domains added yet."
        />

        {expandedDomain ? (
          <Stack spacing={1} sx={{ p: 2, bgcolor: "action.hover", borderRadius: 1 }}>
            <Typography variant="caption" color="text.secondary">
              Publish these DNS records at your provider, then verify:
            </Typography>
            <DnsRecordsList records={expandedDomain.dns_records} />
            {expandedDomain.check_error ? (
              <Typography variant="caption" color="error">
                Last check: {expandedDomain.check_error}
              </Typography>
            ) : null}
          </Stack>
        ) : null}
      </Stack>

      {adding ? <AddDomainDialog onClose={() => setAdding(false)} /> : null}
    </GlassCard>
  );
}

function AddMailDomainDialog({ onClose }: { onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [domain, setDomain] = useState("");

  const mutation = useMutation({
    mutationFn: () => addMailDomain(clientApiOrigin(), accessToken as string, { domain }),
    onSuccess: () => {
      showToast("Sending domain added — publish its DNS records, then verify it.", "success");
      queryClient.invalidateQueries({ queryKey: ["mail-domain"] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this sending domain.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Add a sending domain</DialogTitle>
      <DialogContent>
        <TextField
          label="Domain"
          placeholder="hps.edu.pk"
          size="small"
          fullWidth
          autoFocus
          sx={{ mt: 1 }}
          value={domain}
          onChange={(e) => setDomain(e.target.value)}
          helperText="Outgoing account emails will send from no-reply@this domain once verified."
        />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={!domain.trim() || mutation.isPending} onClick={() => mutation.mutate()}>
          Add
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function MailDomainSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [adding, setAdding] = useState(false);

  const mailDomainQuery = useQuery({
    queryKey: ["mail-domain", accessToken],
    queryFn: () => getMailDomain(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
    retry: false,
  });

  function refresh() {
    queryClient.invalidateQueries({ queryKey: ["mail-domain"] });
  }

  const verifyMutation = useMutation({
    mutationFn: () => verifyMailDomain(clientApiOrigin(), accessToken as string),
    onSuccess: (domain: MailDomain) => {
      showToast(
        domain.status === "verified" ? `${domain.domain} verified.` : "Verification failed — check the DNS records below.",
        domain.status === "verified" ? "success" : "error",
      );
      refresh();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not verify this domain.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: () => deleteMailDomain(clientApiOrigin(), accessToken as string),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not remove this domain.", "error");
    },
  });

  const notFound = mailDomainQuery.error instanceof ApiError && mailDomainQuery.error.status === 404;
  const domain = mailDomainQuery.data;

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2}>
        <Stack direction="row" alignItems="center" justifyContent="space-between">
          <Stack>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Sending domain
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Send account/password emails from your own domain instead of the platform&apos;s.
            </Typography>
          </Stack>
          {notFound ? (
            <Button variant="outlined" startIcon={<AddOutlinedIcon />} onClick={() => setAdding(true)}>
              Add domain
            </Button>
          ) : null}
        </Stack>

        {mailDomainQuery.isPending ? (
          <Typography variant="body2" color="text.secondary">
            Loading…
          </Typography>
        ) : notFound ? (
          <Typography variant="body2" color="text.secondary">
            No sending domain added yet — account emails send from the platform&apos;s own address.
          </Typography>
        ) : !domain ? (
          <Typography variant="body2" color="error">
            Could not load the sending domain.
          </Typography>
        ) : (
          <Stack spacing={1.5}>
            <Stack direction="row" spacing={1.5} alignItems="center">
              <Typography variant="body2">{domain.domain}</Typography>
              <StatusChip status={domain.status} />
            </Stack>
            <Divider />
            <Typography variant="caption" color="text.secondary">
              Publish these DNS records at your provider, then verify:
            </Typography>
            <DnsRecordsList records={domain.dns_records} />
            {domain.check_error ? (
              <Typography variant="caption" color="error">
                Last check: {domain.check_error}
              </Typography>
            ) : null}
            <Stack direction="row" spacing={1.5}>
              {domain.status !== "verified" ? (
                <Button
                  size="small"
                  startIcon={<VerifiedOutlinedIcon fontSize="small" />}
                  disabled={verifyMutation.isPending}
                  onClick={() => verifyMutation.mutate()}
                >
                  Verify
                </Button>
              ) : null}
              <Button
                size="small"
                color="error"
                startIcon={<DeleteOutlineOutlinedIcon fontSize="small" />}
                disabled={deleteMutation.isPending}
                onClick={() => deleteMutation.mutate()}
              >
                Remove
              </Button>
            </Stack>
          </Stack>
        )}
      </Stack>

      {adding ? <AddMailDomainDialog onClose={() => setAdding(false)} /> : null}
    </GlassCard>
  );
}

export default function OrganizationSettingsPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Organization settings
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Custom domains, sending email domain, and identity provider integrations.
        </Typography>
      </Stack>

      <SystemHealthSection />
      <RetentionAndExportSection />
      <CustomDomainsSection />
      <MailDomainSection />
      <MessagingChannelsSection />
      <TwoFactorSettingsSection />
      <RolesSettingsSection />
      <OidcSettingsSection />
      <LtiToolsSection />
      <WebhooksSettingsSection />
    </Stack>
  );
}
