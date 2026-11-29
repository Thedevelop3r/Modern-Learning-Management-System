"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import IconButton from "@mui/material/IconButton";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  issueCertificate,
  listStudentCertificates,
  listTemplates,
  studentCertificatePdf,
} from "@/lib/api/certificates";
import { ApiError } from "@/lib/api/http";
import { triggerBlobDownload } from "@/lib/download";

export default function CertificatesDialog({
  studentId,
  displayName,
  onClose,
}: {
  studentId: string;
  displayName: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [templateId, setTemplateId] = useState("");
  const [downloadingId, setDownloadingId] = useState<string | null>(null);

  const certificatesQuery = useQuery({
    queryKey: ["certificates", studentId, accessToken],
    queryFn: () => listStudentCertificates(clientApiOrigin(), accessToken as string, studentId),
    enabled: !!accessToken,
  });

  const templatesQuery = useQuery({
    queryKey: ["certificate-templates", accessToken],
    queryFn: () => listTemplates(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const issueMutation = useMutation({
    mutationFn: () =>
      issueCertificate(clientApiOrigin(), accessToken as string, studentId, {
        template_id: templateId,
      }),
    onSuccess: () => {
      showToast("Issued.", "success");
      setTemplateId("");
      queryClient.invalidateQueries({ queryKey: ["certificates", studentId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not issue this document.", "error");
    },
  });

  async function download(certificateId: string, fileName: string) {
    if (!accessToken) return;
    setDownloadingId(certificateId);
    try {
      const blob = await studentCertificatePdf(clientApiOrigin(), accessToken, studentId, certificateId);
      triggerBlobDownload(blob, fileName);
    } catch (error) {
      showToast(error instanceof ApiError ? error.message : "Could not download this PDF.", "error");
    } finally {
      setDownloadingId(null);
    }
  }

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>{displayName}&apos;s certificates</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          {certificatesQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Loading…
            </Typography>
          ) : null}
          {(certificatesQuery.data ?? []).length === 0 && !certificatesQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Nothing issued yet.
            </Typography>
          ) : null}
          {(certificatesQuery.data ?? []).map((cert) => (
            <Stack key={cert.id} direction="row" alignItems="center" justifyContent="space-between">
              <Stack direction="row" spacing={1} alignItems="center">
                <Typography variant="body2">{cert.rendered_title}</Typography>
                <Chip size="small" label={cert.kind} variant="outlined" />
              </Stack>
              <IconButton
                size="small"
                aria-label="Download PDF"
                disabled={downloadingId !== null}
                onClick={() => download(cert.id, `${cert.kind}-${cert.id}.pdf`)}
              >
                <DownloadOutlinedIcon fontSize="small" />
              </IconButton>
            </Stack>
          ))}
          <Divider />
          <Typography variant="subtitle2">Issue new</Typography>
          <TextField
            select
            label="Template"
            size="small"
            value={templateId}
            onChange={(e) => setTemplateId(e.target.value)}
            disabled={templatesQuery.isPending}
          >
            {(templatesQuery.data ?? []).map((t) => (
              <MenuItem key={t.id} value={t.id}>
                {t.title} ({t.kind})
              </MenuItem>
            ))}
          </TextField>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
        <Button
          variant="contained"
          disabled={!templateId || issueMutation.isPending}
          onClick={() => issueMutation.mutate()}
        >
          Issue
        </Button>
      </DialogActions>
    </Dialog>
  );
}
