"use client";

import { useState } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Collapse from "@mui/material/Collapse";
import Divider from "@mui/material/Divider";
import Stack from "@mui/material/Stack";
import Step from "@mui/material/Step";
import StepLabel from "@mui/material/StepLabel";
import Stepper from "@mui/material/Stepper";
import Typography from "@mui/material/Typography";
import AddIcon from "@mui/icons-material/Add";
import LogoutIcon from "@mui/icons-material/Logout";
import UploadFileOutlinedIcon from "@mui/icons-material/UploadFileOutlined";
import GlassCard from "@/components/ui/GlassCard";
import PortalShell from "@/components/portal/PortalShell";
import { ApiError } from "@/lib/api/http";
import { STATUS_LABELS, type MyApplication, type PublicPortal } from "@/lib/api/portal";
import {
  applicantMe,
  myApplication,
  myApplications,
  requestDocumentUpload,
  signOutApplicant,
  withdrawApplication,
} from "@/lib/applicantClient";
import { useToast } from "@/lib/toast/ToastContext";

const STATUS_COLOR: Record<string, "default" | "info" | "success" | "error" | "warning"> = {
  submitted: "info",
  under_review: "warning",
  accepted: "success",
  rejected: "error",
  withdrawn: "default",
};

/** The signed-in applicant's applications. `middleware.ts` requires a session. */
export default function ApplicantDashboardPage() {
  const router = useRouter();
  const queryClient = useQueryClient();
  const me = useQuery({ queryKey: ["applicant-me"], queryFn: applicantMe, retry: false });

  async function signOut() {
    await signOutApplicant().catch(() => undefined);
    queryClient.removeQueries({ queryKey: ["applicant-me"] });
    queryClient.removeQueries({ queryKey: ["my-applications"] });
    router.push("/apply");
  }

  return (
    <PortalShell
      action={
        <Button size="small" startIcon={<LogoutIcon />} onClick={() => void signOut()}>
          Sign out
        </Button>
      }
    >
      {(portal) => (
        <Stack spacing={3}>
          <Stack direction={{ xs: "column", sm: "row" }} spacing={2} justifyContent="space-between" alignItems={{ sm: "center" }}>
            <Box sx={{ minWidth: 0 }}>
              <Typography variant="h4" sx={{ fontWeight: 700, fontSize: { xs: 26, md: 32 } }}>
                {me.data ? `Hello, ${me.data.display_name}` : "My applications"}
              </Typography>
              {me.data ? (
                <Typography color="text.secondary" sx={{ overflowWrap: "anywhere" }}>
                  {me.data.email}
                  {me.data.uses_fake_email ? (
                    <>
                      {" · "}
                      <a href={`/fake-email-signin?address=${encodeURIComponent(me.data.email)}`} target="_blank" rel="noreferrer">
                        open fake inbox
                      </a>
                    </>
                  ) : null}
                </Typography>
              ) : null}
            </Box>
            {portal.accepting_applications ? (
              <Button component={Link} href="/apply/new" variant="contained" startIcon={<AddIcon />}>
                New application
              </Button>
            ) : (
              <Chip label="Admissions closed" />
            )}
          </Stack>
          <ApplicationList portal={portal} />
        </Stack>
      )}
    </PortalShell>
  );
}

function ApplicationList({ portal }: { portal: PublicPortal }) {
  const applications = useQuery({ queryKey: ["my-applications"], queryFn: myApplications });
  if (applications.isLoading) {
    return (
      <Box sx={{ textAlign: "center", py: 6 }}>
        <CircularProgress />
      </Box>
    );
  }
  if (applications.isError) {
    return <Alert severity="error">Couldn&apos;t load your applications.</Alert>;
  }
  const list = applications.data ?? [];
  if (list.length === 0) {
    return (
      <GlassCard sx={{ p: 4, textAlign: "center" }}>
        <Typography sx={{ mb: 2 }}>You haven&apos;t applied yet.</Typography>
        {portal.accepting_applications ? (
          <Button component={Link} href="/apply/new" variant="contained">
            Start an application
          </Button>
        ) : (
          <Typography color="text.secondary">Come back when admissions open.</Typography>
        )}
      </GlassCard>
    );
  }
  return (
    <Stack spacing={2}>
      {list.map((application) => (
        <ApplicationCard key={application.id} application={application} portal={portal} />
      ))}
    </Stack>
  );
}

function steps(application: MyApplication): { labels: string[]; active: number; failed: boolean } {
  const decision =
    application.status === "accepted"
      ? "Accepted"
      : application.status === "rejected"
        ? "Not offered a place"
        : application.status === "withdrawn"
          ? "Withdrawn"
          : "Decision";
  const labels = ["Submitted", "Under review", application.entrance_test_date ? "Entrance test" : null, decision].filter(
    (l): l is string => l !== null,
  );
  const reached =
    application.status === "submitted"
      ? 0
      : application.status === "under_review"
        ? application.entrance_test_date
          ? 2
          : 1
        : labels.length - 1;
  return {
    labels,
    active: application.status === "accepted" ? labels.length : reached,
    failed: application.status === "rejected" || application.status === "withdrawn",
  };
}

function ApplicationCard({ application, portal }: { application: MyApplication; portal: PublicPortal }) {
  const queryClient = useQueryClient();
  const { showToast } = useToast();
  const [open, setOpen] = useState(false);
  const detail = useQuery({
    queryKey: ["my-application", application.id],
    queryFn: () => myApplication(application.id),
    enabled: open,
  });
  const withdraw = useMutation({
    mutationFn: () => withdrawApplication(application.id),
    onSuccess: () => {
      showToast("Application withdrawn", "success");
      void queryClient.invalidateQueries({ queryKey: ["my-applications"] });
      void queryClient.invalidateQueries({ queryKey: ["my-application", application.id] });
    },
    onError: (err) => showToast(err instanceof ApiError ? err.message : "Couldn't withdraw", "error"),
  });
  const upload = useMutation({
    mutationFn: async (file: File) => {
      const target = await requestDocumentUpload(application.id, file);
      const response = await fetch(target.upload_url, {
        method: "PUT",
        headers: { "Content-Type": file.type || "application/octet-stream" },
        body: file,
      });
      if (!response.ok) throw new Error(`Upload failed (${response.status})`);
    },
    onSuccess: () => {
      showToast("Document uploaded", "success");
      void queryClient.invalidateQueries({ queryKey: ["my-application", application.id] });
    },
    onError: (err) =>
      showToast(err instanceof Error ? err.message : "Couldn't upload the document", "error"),
  });
  const { labels, active, failed } = steps(application);
  const pending = application.status === "submitted" || application.status === "under_review";

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2}>
        <Stack direction="row" spacing={1.5} alignItems="center" justifyContent="space-between">
          <Box sx={{ minWidth: 0 }}>
            <Typography variant="h6" sx={{ fontWeight: 700 }} noWrap>
              {application.program_name}
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Submitted {new Date(application.submitted_at).toLocaleDateString()}
            </Typography>
          </Box>
          <Chip label={STATUS_LABELS[application.status]} color={STATUS_COLOR[application.status]} />
        </Stack>

        <Stepper activeStep={active} alternativeLabel sx={{ overflowX: "auto", pb: 0.5 }}>
          {labels.map((label, index) => (
            <Step key={label} completed={index < active}>
              <StepLabel error={failed && index === labels.length - 1}>{label}</StepLabel>
            </Step>
          ))}
        </Stepper>

        {application.entrance_test_date && pending ? (
          <Alert severity="info">
            Entrance test: {new Date(`${application.entrance_test_date}T00:00:00`).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: "numeric" })}
            {application.entrance_test_starts_at ? `, ${application.entrance_test_starts_at}–${application.entrance_test_ends_at ?? ""}` : ""}
            {application.entrance_test_room ? ` in ${application.entrance_test_room}` : ""}.
          </Alert>
        ) : null}
        {application.status === "accepted" ? (
          <Alert severity="success">
            Congratulations! Your school email is{" "}
            <strong style={{ overflowWrap: "anywhere" }}>{application.lms_email ?? "being set up"}</strong>. Your
            temporary password was emailed to your applicant address; sign in at{" "}
            <Link href={`/?tenant=${portal.organization_slug}`}>{portal.organization_name}&apos;s LMS</Link> and
            choose your own password. A welcome message is waiting in your new mailbox.
          </Alert>
        ) : null}
        {application.review_notes ? (
          <Typography variant="body2" sx={{ whiteSpace: "pre-wrap" }}>
            <strong>Note from admissions:</strong> {application.review_notes}
          </Typography>
        ) : null}

        <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
          <Button size="small" onClick={() => setOpen((v) => !v)}>
            {open ? "Hide details" : "Show details"}
          </Button>
          {pending ? (
            <>
              <Button size="small" component="label" startIcon={<UploadFileOutlinedIcon />} disabled={upload.isPending}>
                {upload.isPending ? "Uploading…" : "Add document"}
                <input
                  hidden
                  type="file"
                  onChange={(e) => {
                    const file = e.target.files?.[0];
                    if (file) upload.mutate(file);
                    e.target.value = "";
                  }}
                />
              </Button>
              <Button
                size="small"
                color="error"
                disabled={withdraw.isPending}
                onClick={() => {
                  if (window.confirm("Withdraw this application? This can't be undone.")) withdraw.mutate();
                }}
              >
                Withdraw
              </Button>
            </>
          ) : null}
        </Stack>

        <Collapse in={open} unmountOnExit>
          <Divider sx={{ mb: 2 }} />
          {detail.isLoading ? (
            <CircularProgress size={24} />
          ) : detail.data ? (
            <Stack spacing={1.5}>
              <Detail label="Name" value={`${detail.data.first_name} ${detail.data.last_name}`} />
              <Detail label="Date of birth" value={detail.data.date_of_birth} />
              <Detail label="Phone" value={detail.data.phone} />
              <Detail label="Guardian" value={[detail.data.guardian_name, detail.data.guardian_email, detail.data.guardian_phone].filter(Boolean).join(" · ") || null} />
              {detail.data.answers.map((a) => (
                <Detail key={a.label} label={a.label} value={a.value} />
              ))}
              <Detail
                label="Documents"
                value={detail.data.documents.map((d) => d.file_name).join(", ") || "None yet"}
              />
            </Stack>
          ) : (
            <Alert severity="error">Couldn&apos;t load the details.</Alert>
          )}
        </Collapse>
      </Stack>
    </GlassCard>
  );
}

function Detail({ label, value }: { label: string; value: string | null }) {
  if (!value) return null;
  return (
    <Box>
      <Typography variant="caption" color="text.secondary">
        {label}
      </Typography>
      <Typography variant="body2" sx={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
        {value}
      </Typography>
    </Box>
  );
}
