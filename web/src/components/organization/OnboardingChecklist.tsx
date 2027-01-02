"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { useQuery } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import Chip from "@mui/material/Chip";
import IconButton from "@mui/material/IconButton";
import LinearProgress from "@mui/material/LinearProgress";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import CheckCircleOutlineIcon from "@mui/icons-material/CheckCircleOutline";
import CloseIcon from "@mui/icons-material/Close";
import ArrowForwardIcon from "@mui/icons-material/ArrowForward";
import RocketLaunchOutlinedIcon from "@mui/icons-material/RocketLaunchOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { getSystemHealth } from "@/lib/api/system";
import { listAcademicYears } from "@/lib/api/academicYears";

const DISMISSED_KEY = "mlms_onboarding_checklist_dismissed";
const MANUAL_KEY = "mlms_onboarding_checklist_manual";

interface Props {
  activeStudents: number;
  activeStaff: number;
  sections: number;
  dashboardLoading: boolean;
}

interface ChecklistStep {
  id: string;
  title: string;
  description: string;
  href: string;
  actionLabel: string;
  autoCompleted: boolean;
  manualToggleable?: boolean;
}

export default function OnboardingChecklist({
  activeStudents,
  activeStaff,
  sections,
  dashboardLoading,
}: Props) {
  const { accessToken } = useAuth();
  const [dismissed, setDismissed] = useState(true);
  const [manualDone, setManualDone] = useState<Record<string, boolean>>({});

  useEffect(() => {
    try {
      const isDismissed = window.localStorage.getItem(DISMISSED_KEY) === "1";
      setDismissed(isDismissed);
      const raw = window.localStorage.getItem(MANUAL_KEY);
      if (raw) {
        setManualDone(JSON.parse(raw) as Record<string, boolean>);
      }
    } catch {
      setDismissed(false);
    }
  }, []);

  const healthQuery = useQuery({
    queryKey: ["system-health-onboarding", accessToken],
    queryFn: () => getSystemHealth(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken && !dismissed,
    retry: false,
  });

  const yearsQuery = useQuery({
    queryKey: ["academic-years-onboarding", accessToken],
    queryFn: () => listAcademicYears(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken && !dismissed,
    retry: false,
  });

  if (dismissed || dashboardLoading) {
    return null;
  }

  const isStandalone = healthQuery.data?.deployment_mode === "standalone";
  const coursesCount = healthQuery.data?.courses_count ?? 0;
  const academicYearsCount = yearsQuery.data?.length ?? 0;

  const steps: ChecklistStep[] = [
    {
      id: "branding",
      title: "Configure organization branding and domain",
      description: "Upload your institution logo, theme colors, and custom domain settings.",
      href: "/organization/settings",
      actionLabel: "Open settings",
      autoCompleted: false,
      manualToggleable: true,
    },
    {
      id: "smtp",
      title: "Verify email (SMTP) and storage health",
      description: "Send a test email from System Health to confirm invitations and alerts work.",
      href: "/organization/settings",
      actionLabel: "Test email",
      autoCompleted: false,
      manualToggleable: true,
    },
    {
      id: "structure",
      title: "Create your first academic year and program",
      description: "Set up campuses, academic terms, and course sections for enrollment.",
      href: "/organization/programs",
      actionLabel: "Configure programs",
      autoCompleted: academicYearsCount > 0 || sections > 0,
    },
    {
      id: "staff",
      title: "Invite staff and instructors",
      description: "Add teachers, registrars, and administrators with role-based permissions.",
      href: "/organization/staff",
      actionLabel: "Manage staff",
      autoCompleted: activeStaff > 0,
    },
    {
      id: "courses",
      title: "Create your first course",
      description: "Build a course shell with modules, lessons, and assessments.",
      href: "/organization/courses",
      actionLabel: "Create course",
      autoCompleted: coursesCount > 0,
    },
    {
      id: "students",
      title: "Admit your first student",
      description: "Enroll a student directly or open your public admissions portal.",
      href: "/organization/admissions",
      actionLabel: "Open admissions",
      autoCompleted: activeStudents > 0,
    },
  ];

  const completedCount = steps.filter((s) => s.autoCompleted || manualDone[s.id]).length;
  const allDone = completedCount === steps.length;

  const looksBrandNew = activeStudents === 0 || activeStaff === 0 || sections === 0;
  if (!isStandalone && !looksBrandNew) {
    return null;
  }
  if (allDone) {
    return null;
  }

  function handleDismiss() {
    setDismissed(true);
    try {
      window.localStorage.setItem(DISMISSED_KEY, "1");
    } catch {
      // Ignore storage errors in restricted browsing modes.
    }
  }

  function toggleManual(id: string) {
    const next = { ...manualDone, [id]: !manualDone[id] };
    setManualDone(next);
    try {
      window.localStorage.setItem(MANUAL_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage errors.
    }
  }

  const progressPct = Math.round((completedCount / steps.length) * 100);

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2}>
        <Stack direction="row" justifyContent="space-between" alignItems="flex-start" spacing={2}>
          <Stack direction="row" spacing={1.5} alignItems="center">
            <RocketLaunchOutlinedIcon color="primary" />
            <Box>
              <Stack direction="row" spacing={1} alignItems="center">
                <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                  Quick-start onboarding checklist
                </Typography>
                {isStandalone && <Chip label="Standalone" size="small" color="primary" variant="outlined" />}
                <Chip
                  label={`${completedCount} / ${steps.length} complete`}
                  size="small"
                  variant="outlined"
                />
              </Stack>
              <Typography variant="body2" color="text.secondary">
                Complete these steps to get your institution ready for staff and students.
              </Typography>
            </Box>
          </Stack>
          <IconButton
            size="small"
            aria-label="Dismiss onboarding checklist"
            onClick={handleDismiss}
          >
            <CloseIcon fontSize="small" />
          </IconButton>
        </Stack>

        <LinearProgress
          variant="determinate"
          value={progressPct}
          sx={{ height: 6, borderRadius: 3 }}
        />

        <Stack spacing={1}>
          {steps.map((step) => {
            const done = step.autoCompleted || !!manualDone[step.id];
            return (
              <Stack
                key={step.id}
                direction={{ xs: "column", sm: "row" }}
                spacing={1.5}
                alignItems={{ xs: "flex-start", sm: "center" }}
                justifyContent="space-between"
                sx={{
                  p: 1.5,
                  borderRadius: 1.5,
                  border: "1px solid",
                  borderColor: "divider",
                  opacity: done ? 0.72 : 1,
                }}
              >
                <Stack direction="row" spacing={1.25} alignItems="center">
                  {step.manualToggleable ? (
                    <Checkbox
                      size="small"
                      checked={done}
                      onChange={() => toggleManual(step.id)}
                      inputProps={{ "aria-label": `Mark ${step.title} complete` }}
                    />
                  ) : (
                    <CheckCircleOutlineIcon
                      fontSize="small"
                      color={done ? "success" : "disabled"}
                      sx={{ ml: 1 }}
                    />
                  )}
                  <Box>
                    <Typography
                      variant="body2"
                      sx={{
                        fontWeight: 600,
                        textDecoration: done ? "line-through" : "none",
                      }}
                    >
                      {step.title}
                    </Typography>
                    <Typography variant="caption" color="text.secondary">
                      {step.description}
                    </Typography>
                  </Box>
                </Stack>
                <Button
                  component={Link}
                  href={step.href}
                  size="small"
                  variant={done ? "text" : "outlined"}
                  endIcon={<ArrowForwardIcon fontSize="small" />}
                  sx={{ flexShrink: 0 }}
                >
                  {step.actionLabel}
                </Button>
              </Stack>
            );
          })}
        </Stack>
      </Stack>
    </GlassCard>
  );
}
