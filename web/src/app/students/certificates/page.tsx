"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myCertificatePdf, myCertificates } from "@/lib/api/certificates";
import { ApiError } from "@/lib/api/http";
import { triggerBlobDownload } from "@/lib/download";
import type { CertificateIssuance } from "@/lib/api/types";

export default function StudentCertificatesPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [downloadingId, setDownloadingId] = useState<string | null>(null);

  const certificatesQuery = useQuery({
    queryKey: ["my-certificates", accessToken],
    queryFn: () => myCertificates(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  async function download(cert: CertificateIssuance) {
    if (!accessToken) return;
    setDownloadingId(cert.id);
    try {
      const blob = await myCertificatePdf(clientApiOrigin(), accessToken, cert.id);
      triggerBlobDownload(blob, `${cert.kind}-${cert.id}.pdf`);
    } catch (error) {
      showToast(error instanceof ApiError ? error.message : "Could not download this PDF.", "error");
    } finally {
      setDownloadingId(null);
    }
  }

  const columns: DataTableColumn<CertificateIssuance>[] = [
    { key: "title", header: "Document", render: (c) => c.rendered_title },
    { key: "kind", header: "Kind", render: (c) => <Chip size="small" label={c.kind} variant="outlined" /> },
    { key: "issued", header: "Issued", render: (c) => c.issued_at.slice(0, 10) },
    {
      key: "download",
      header: "",
      align: "right",
      render: (c) => (
        <Button
          size="small"
          startIcon={<DownloadOutlinedIcon />}
          disabled={downloadingId !== null}
          onClick={() => download(c)}
        >
          Download
        </Button>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Certificates
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Certificates, ID cards and offer letters issued to you.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={certificatesQuery.data}
          rowKey={(c) => c.id}
          isLoading={certificatesQuery.isPending}
          error={certificatesQuery.error as Error | null}
          onRetry={() => certificatesQuery.refetch()}
          emptyMessage="Nothing has been issued to you yet."
        />
      </GlassCard>
    </Stack>
  );
}
