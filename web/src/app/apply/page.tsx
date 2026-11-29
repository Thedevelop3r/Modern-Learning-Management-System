"use client";

import Link from "next/link";
import { useQuery } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import CampaignOutlinedIcon from "@mui/icons-material/CampaignOutlined";
import GlassCard from "@/components/ui/GlassCard";
import PortalShell from "@/components/portal/PortalShell";
import type { PublicPortal } from "@/lib/api/portal";
import { applicantMe } from "@/lib/applicantClient";

/**
 * An organisation's admission portal (`/apply?tenant={slug}`): what it says
 * about admissions, its programs and news, and the way in for applicants.
 */
export default function AdmissionPortalPage() {
  const me = useQuery({ queryKey: ["applicant-me"], queryFn: applicantMe, retry: false });
  const signedIn = Boolean(me.data);
  return (
    <PortalShell
      action={
        signedIn ? (
          <Button component={Link} href="/apply/dashboard" variant="contained" size="small">
            My applications
          </Button>
        ) : (
          <Button component={Link} href="/apply/signin" size="small">
            Sign in
          </Button>
        )
      }
    >
      {(portal) => <PortalBody portal={portal} signedIn={signedIn} />}
    </PortalShell>
  );
}

function PortalBody({ portal, signedIn }: { portal: PublicPortal; signedIn: boolean }) {
  const dates =
    portal.opens_on || portal.closes_on
      ? [portal.opens_on && `opens ${formatDate(portal.opens_on)}`, portal.closes_on && `closes ${formatDate(portal.closes_on)}`]
          .filter(Boolean)
          .join(", ")
      : null;
  return (
    <Stack spacing={3}>
      <Stack spacing={1.5}>
        <Chip
          label={portal.accepting_applications ? "Admissions open" : "Admissions closed"}
          color={portal.accepting_applications ? "success" : "default"}
          sx={{ alignSelf: "flex-start", fontWeight: 600 }}
        />
        <Typography variant="h3" sx={{ fontWeight: 800, fontSize: { xs: 30, md: 42 }, lineHeight: 1.1 }}>
          {portal.headline ?? `Apply to ${portal.organization_name}`}
        </Typography>
        {dates ? (
          <Typography color="text.secondary" sx={{ textTransform: "capitalize" }}>
            {dates}
          </Typography>
        ) : null}
      </Stack>

      <Stack direction={{ xs: "column", sm: "row" }} spacing={1.5}>
        {signedIn ? (
          <Button component={Link} href="/apply/dashboard" variant="contained" size="large">
            Go to my applications
          </Button>
        ) : (
          <>
            <Button component={Link} href="/apply/signup" variant="contained" size="large">
              Create an account to apply
            </Button>
            <Button component={Link} href="/apply/signin" variant="outlined" size="large">
              I already have an account
            </Button>
          </>
        )}
      </Stack>

      {!portal.accepting_applications ? (
        <Alert severity="info">
          Applications aren&apos;t being accepted right now. You can still create an account and
          come back when admissions open.
        </Alert>
      ) : null}

      {portal.intro ? (
        <GlassCard sx={{ p: { xs: 2.5, md: 3.5 } }}>
          <Text>{portal.intro}</Text>
        </GlassCard>
      ) : null}

      <Stack direction={{ xs: "column", md: "row" }} spacing={3} alignItems="stretch">
        <GlassCard sx={{ p: { xs: 2.5, md: 3.5 }, flex: 1 }}>
          <Typography variant="h6" sx={{ fontWeight: 700, mb: 1.5 }}>
            Programs
          </Typography>
          {portal.programs.length === 0 ? (
            <Typography color="text.secondary">No programs are listed yet.</Typography>
          ) : (
            <Stack divider={<Divider flexItem />} spacing={1.25}>
              {portal.programs.map((program) => (
                <Stack key={program.id} direction="row" spacing={1.5} alignItems="baseline">
                  <Typography variant="body2" color="text.secondary" sx={{ minWidth: 64, fontFamily: "monospace" }}>
                    {program.code}
                  </Typography>
                  <Typography>{program.name}</Typography>
                </Stack>
              ))}
            </Stack>
          )}
        </GlassCard>

        {portal.requirements ? (
          <GlassCard sx={{ p: { xs: 2.5, md: 3.5 }, flex: 1 }}>
            <Typography variant="h6" sx={{ fontWeight: 700, mb: 1.5 }}>
              Requirements
            </Typography>
            <Text>{portal.requirements}</Text>
          </GlassCard>
        ) : null}
      </Stack>

      {portal.announcements.length > 0 ? (
        <GlassCard sx={{ p: { xs: 2.5, md: 3.5 } }}>
          <Stack direction="row" spacing={1} alignItems="center" sx={{ mb: 2 }}>
            <CampaignOutlinedIcon color="primary" />
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Announcements
            </Typography>
          </Stack>
          <Stack spacing={2.5} divider={<Divider flexItem />}>
            {portal.announcements.map((a) => (
              <Box key={a.id}>
                <Typography sx={{ fontWeight: 600 }}>{a.title}</Typography>
                <Typography variant="caption" color="text.secondary">
                  {new Date(a.created_at).toLocaleDateString()}
                </Typography>
                <Text sx={{ mt: 1 }}>{a.body}</Text>
              </Box>
            ))}
          </Stack>
        </GlassCard>
      ) : null}

      {portal.contact_email || portal.contact_phone ? (
        <Typography variant="body2" color="text.secondary">
          Questions? Contact admissions
          {portal.contact_email ? (
            <>
              {" "}
              at <a href={`mailto:${portal.contact_email}`}>{portal.contact_email}</a>
            </>
          ) : null}
          {portal.contact_phone ? <> or call {portal.contact_phone}</> : null}.
        </Typography>
      ) : null}
    </Stack>
  );
}

/** Plain text with its line breaks kept; never HTML. */
function Text({ children, sx }: { children: string; sx?: object }) {
  return (
    <Typography component="div" sx={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", lineHeight: 1.7, ...sx }}>
      {children}
    </Typography>
  );
}

function formatDate(date: string): string {
  return new Date(`${date}T00:00:00`).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" });
}
