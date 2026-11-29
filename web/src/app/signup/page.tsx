"use client";

import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Link from "next/link";
import Alert from "@mui/material/Alert";
import Autocomplete from "@mui/material/Autocomplete";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import CircularProgress from "@mui/material/CircularProgress";
import FormControlLabel from "@mui/material/FormControlLabel";
import InputAdornment from "@mui/material/InputAdornment";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import Step from "@mui/material/Step";
import StepLabel from "@mui/material/StepLabel";
import Stepper from "@mui/material/Stepper";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import CheckCircleOutlineIcon from "@mui/icons-material/CheckCircleOutline";
import ErrorOutlineIcon from "@mui/icons-material/ErrorOutline";
import MarkEmailReadOutlinedIcon from "@mui/icons-material/MarkEmailReadOutlined";
import GlassCard from "@/components/ui/GlassCard";
import PublicShell from "@/components/public/PublicShell";
import { ApiError } from "@/lib/api/http";
import {
  LOCALES,
  SIZE_BANDS,
  isPlausibleEmail,
  signupProblems,
  suggestSlug,
  type OrganizationKind,
  type SignupRequest,
  type SignupResponse,
  type SizeBand,
  type SlugAvailability,
} from "@/lib/api/signup";
import { checkSlug, submitSignup } from "@/lib/signupClient";
import { getFakeMailStatus } from "@/lib/fakeMailClient";
import FakeCredentials from "@/components/mail/FakeCredentials";
import { browserTimeZone, countryOptions, timeZoneOptions } from "@/lib/regions";
import { useClientValue } from "@/lib/useClientValue";

const STEPS = ["Organisation", "Your account", "Review"];
const KINDS: { value: OrganizationKind; label: string }[] = [
  { value: "school", label: "School" },
  { value: "college", label: "College" },
  { value: "university", label: "University" },
];

type Form = {
  name: string;
  slug: string;
  kind: OrganizationKind;
  sizeBand: SizeBand;
  countryCode: string;
  timezone: string;
  locale: string;
  phone: string;
  adminName: string;
  adminEmail: string;
  useFakeEmail: boolean;
  password: string;
  confirmPassword: string;
  acceptTerms: boolean;
  acceptDpa: boolean;
};

type SlugCheck =
  | { state: "idle" }
  | { state: "checking" }
  | { state: "done"; result: SlugAvailability }
  | { state: "error" };

export default function SignupPage() {
  const countries = useMemo(() => countryOptions(), []);
  const timeZones = useMemo(() => timeZoneOptions(), []);
  const [step, setStep] = useState(0);
  const [form, setForm] = useState<Form>({
    name: "",
    slug: "",
    kind: "school",
    sizeBand: "101-500",
    countryCode: "PK",
    timezone: "",
    locale: "en",
    phone: "",
    adminName: "",
    adminEmail: "",
    useFakeEmail: false,
    password: "",
    confirmPassword: "",
    acceptTerms: false,
    acceptDpa: false,
  });
  const [slugEdited, setSlugEdited] = useState(false);
  // The last answer from the backend, for the slug it was about.
  const [slugAnswer, setSlugAnswer] = useState<
    { slug: string; result: SlugAvailability } | { slug: string; failed: true } | null
  >(null);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<SignupResponse | null>(null);
  const fakeMail = useQuery({ queryKey: ["fake-mail-status"], queryFn: getFakeMailStatus });

  // The browser's own zone is the likeliest answer until one is chosen.
  const defaultTimeZone = useClientValue(browserTimeZone, "UTC");
  const timezone = form.timezone || defaultTimeZone;

  function update<K extends keyof Form>(key: K, value: Form[K]) {
    setForm((f) => ({ ...f, [key]: value }));
  }

  function updateName(name: string) {
    setForm((f) => ({ ...f, name, slug: slugEdited ? f.slug : suggestSlug(name) }));
  }

  const trimmedSlug = form.slug.trim();
  const slugCheck: SlugCheck = !trimmedSlug
    ? { state: "idle" }
    : slugAnswer?.slug !== trimmedSlug
      ? { state: "checking" }
      : "failed" in slugAnswer
        ? { state: "error" }
        : { state: "done", result: slugAnswer.result };

  // Ask the backend whether the address is free, once typing pauses.
  useEffect(() => {
    if (!trimmedSlug) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      checkSlug(trimmedSlug)
        .then((result) => !cancelled && setSlugAnswer({ slug: trimmedSlug, result }))
        .catch(() => !cancelled && setSlugAnswer({ slug: trimmedSlug, failed: true }));
    }, 400);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [trimmedSlug]);

  const request: SignupRequest = {
    organization: {
      name: form.name.trim(),
      slug: form.slug.trim().toLowerCase(),
      kind: form.kind,
      country_code: form.countryCode,
      timezone,
      default_locale: form.locale,
      size_band: form.sizeBand,
      contact_phone: form.phone.trim(),
    },
    admin: {
      display_name: form.adminName.trim(),
      email: form.useFakeEmail ? "" : form.adminEmail.trim(),
      password: form.password,
      ...(form.useFakeEmail ? { use_fake_email: true } : {}),
    },
    accept_terms: form.acceptTerms,
    accept_dpa: form.acceptDpa,
  };

  const slugOk = slugCheck.state === "done" && slugCheck.result.available;
  const organisationProblems = signupProblems({ ...request, admin: VALID_ADMIN, accept_terms: true, accept_dpa: true });
  const accountProblems = signupProblems({
    ...request,
    organization: VALID_ORGANIZATION,
    accept_terms: true,
    accept_dpa: true,
  });
  if (form.password && form.confirmPassword !== form.password) {
    accountProblems.push("The two passwords don't match.");
  }

  const canContinue =
    step === 0 ? organisationProblems.length === 0 && slugOk : step === 1 ? accountProblems.length === 0 : true;

  async function handleSubmit() {
    setError(null);
    const problems = signupProblems(request);
    if (problems.length > 0) {
      setError(problems[0]);
      return;
    }
    setSubmitting(true);
    try {
      setDone(await submitSignup(request));
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Signup failed. Try again in a moment.");
      if (err instanceof ApiError && err.status === 409) setStep(0);
    } finally {
      setSubmitting(false);
    }
  }

  if (done) {
    return (
      <PublicShell>
        <CheckYourEmail response={done} email={done.fake_mailbox?.address ?? request.admin.email} />
      </PublicShell>
    );
  }

  return (
    <PublicShell
      action={
        <Typography variant="body2" color="text.secondary">
          Already set up? <Link href="/">Sign in</Link>
        </Typography>
      }
    >
      <Stack spacing={3}>
        <Stack spacing={0.75}>
          <Typography variant="h4" sx={{ fontWeight: 700, fontSize: { xs: 26, md: 32 } }}>
            Create your organisation
          </Typography>
          <Typography color="text.secondary">
            Set up a workspace for your school, college or university. You&apos;ll be its first
            administrator.
          </Typography>
        </Stack>

        <Stepper activeStep={step} alternativeLabel>
          {STEPS.map((label) => (
            <Step key={label}>
              <StepLabel>{label}</StepLabel>
            </Step>
          ))}
        </Stepper>

        <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
          <Box
            component="form"
            noValidate
            onSubmit={(e) => {
              e.preventDefault();
              if (step < 2) {
                if (canContinue) setStep(step + 1);
              } else {
                void handleSubmit();
              }
            }}
          >
            <Stack spacing={2.5}>
              {step === 0 ? (
                <>
                  <TextField
                    label="Organisation name"
                    placeholder="High Physics School"
                    value={form.name}
                    onChange={(e) => updateName(e.target.value)}
                    fullWidth
                    required
                    autoFocus
                  />
                  <TextField
                    label="Organisation address"
                    value={form.slug}
                    onChange={(e) => {
                      setSlugEdited(true);
                      update("slug", e.target.value.toLowerCase().replace(/\s+/g, "-"));
                    }}
                    fullWidth
                    required
                    slotProps={{
                      input: {
                        endAdornment: (
                          <InputAdornment position="end">
                            <SlugStatus check={slugCheck} />
                          </InputAdornment>
                        ),
                      },
                    }}
                    helperText={slugHelper(slugCheck, form.slug)}
                    error={slugCheck.state === "done" && !slugCheck.result.available}
                  />
                  <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
                    <TextField
                      select
                      label="Type"
                      value={form.kind}
                      onChange={(e) => update("kind", e.target.value as OrganizationKind)}
                      fullWidth
                    >
                      {KINDS.map((k) => (
                        <MenuItem key={k.value} value={k.value}>
                          {k.label}
                        </MenuItem>
                      ))}
                    </TextField>
                    <TextField
                      select
                      label="Students and staff"
                      value={form.sizeBand}
                      onChange={(e) => update("sizeBand", e.target.value as SizeBand)}
                      fullWidth
                    >
                      {SIZE_BANDS.map((band) => (
                        <MenuItem key={band} value={band}>
                          {band}
                        </MenuItem>
                      ))}
                    </TextField>
                  </Stack>
                  <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
                    <Autocomplete
                      options={countries}
                      value={countries.find((c) => c.code === form.countryCode) ?? null}
                      onChange={(_, value) => update("countryCode", value?.code ?? "")}
                      getOptionLabel={(c) => c.name}
                      isOptionEqualToValue={(a, b) => a.code === b.code}
                      renderInput={(params) => <TextField {...params} label="Country" required />}
                      fullWidth
                    />
                    <Autocomplete
                      options={timeZones}
                      value={timezone}
                      onChange={(_, value) => update("timezone", value ?? "")}
                      renderInput={(params) => <TextField {...params} label="Time zone" required />}
                      fullWidth
                    />
                  </Stack>
                  <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
                    <TextField
                      select
                      label="Default language"
                      value={form.locale}
                      onChange={(e) => update("locale", e.target.value)}
                      fullWidth
                    >
                      {LOCALES.map((l) => (
                        <MenuItem key={l.code} value={l.code}>
                          {l.label}
                        </MenuItem>
                      ))}
                    </TextField>
                    <TextField
                      label="Contact phone"
                      placeholder="+92-42-1234567"
                      value={form.phone}
                      onChange={(e) => update("phone", e.target.value)}
                      fullWidth
                      required
                      helperText="The front office, not your personal number"
                    />
                  </Stack>
                </>
              ) : null}

              {step === 1 ? (
                <>
                  <TextField
                    label="Your name"
                    value={form.adminName}
                    onChange={(e) => update("adminName", e.target.value)}
                    fullWidth
                    required
                    autoFocus
                    autoComplete="name"
                  />
                  {form.useFakeEmail ? null : (
                    <TextField
                      label="Your email"
                      type="email"
                      value={form.adminEmail}
                      onChange={(e) => update("adminEmail", e.target.value)}
                      fullWidth
                      required
                      autoComplete="email"
                      error={Boolean(form.adminEmail) && !isPlausibleEmail(form.adminEmail)}
                      helperText="We'll send a link here to confirm it's you"
                    />
                  )}
                  {fakeMail.data?.enabled ? (
                    <Box>
                      <FormControlLabel
                        control={
                          <Checkbox
                            checked={form.useFakeEmail}
                            onChange={(e) => update("useFakeEmail", e.target.checked)}
                          />
                        }
                        label="Use a fake email (development)"
                      />
                      {form.useFakeEmail ? (
                        <Typography variant="body2" color="text.secondary" sx={{ ml: 4 }}>
                          We&apos;ll make up an address and an inbox for you, at{" "}
                          <code>@{fakeMail.data.domain}</code>. The confirmation link goes there;
                          read it at <Link href="/fake-email-signin">Fake email</Link>. You&apos;ll
                          sign in to your organisation with that address and the password below.
                        </Typography>
                      ) : null}
                    </Box>
                  ) : null}
                  <TextField
                    label="Password"
                    type="password"
                    value={form.password}
                    onChange={(e) => update("password", e.target.value)}
                    fullWidth
                    required
                    autoComplete="new-password"
                    helperText="At least 12 characters. A few unrelated words work well."
                  />
                  <TextField
                    label="Confirm password"
                    type="password"
                    value={form.confirmPassword}
                    onChange={(e) => update("confirmPassword", e.target.value)}
                    fullWidth
                    required
                    autoComplete="new-password"
                    error={Boolean(form.confirmPassword) && form.confirmPassword !== form.password}
                  />
                </>
              ) : null}

              {step === 2 ? (
                <>
                  <Summary request={request} countryName={countries.find((c) => c.code === form.countryCode)?.name} />
                  <Stack spacing={0.5}>
                    <FormControlLabel
                      control={
                        <Checkbox
                          checked={form.acceptTerms}
                          onChange={(e) => update("acceptTerms", e.target.checked)}
                        />
                      }
                      label="I accept the Terms of Service on behalf of this organisation"
                    />
                    <FormControlLabel
                      control={
                        <Checkbox
                          checked={form.acceptDpa}
                          onChange={(e) => update("acceptDpa", e.target.checked)}
                        />
                      }
                      label="I accept the Data Processing Addendum"
                    />
                  </Stack>
                </>
              ) : null}

              {step < 2 && !canContinue ? (
                <ProblemHint problems={step === 0 ? organisationProblems : accountProblems} touched={step === 0 ? Boolean(form.name) : Boolean(form.adminName || form.adminEmail || form.password)} />
              ) : null}

              {error ? <Alert severity="error">{error}</Alert> : null}

              <Stack direction="row" spacing={1.5} justifyContent="space-between">
                <Button disabled={step === 0 || submitting} onClick={() => setStep(step - 1)}>
                  Back
                </Button>
                {step < 2 ? (
                  <Button type="submit" variant="contained" disabled={!canContinue}>
                    Continue
                  </Button>
                ) : (
                  <Button
                    type="submit"
                    variant="contained"
                    disabled={submitting || !form.acceptTerms || !form.acceptDpa}
                  >
                    {submitting ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Create organisation"}
                  </Button>
                )}
              </Stack>
            </Stack>
          </Box>
        </GlassCard>
      </Stack>
    </PublicShell>
  );
}

// Stand-ins for the half of the form a step doesn't cover, so
// `signupProblems` reports only the current step's own problems.
const VALID_ADMIN = { display_name: "x", email: "x@x.xx", password: "x".repeat(12) };
const VALID_ORGANIZATION: SignupRequest["organization"] = {
  name: "xx",
  slug: "xxx",
  kind: "school",
  country_code: "PK",
  timezone: "UTC",
  default_locale: "en",
  size_band: "1-100",
  contact_phone: "12345",
};

function slugHelper(check: SlugCheck, slug: string): string {
  const host = `${slug || "your-school"}.modernlms`;
  if (check.state === "done" && !check.result.available) return check.result.reason ?? "Not available";
  if (check.state === "error") return "Couldn't check this address right now";
  return `Your workspace address: ${host}`;
}

function SlugStatus({ check }: { check: SlugCheck }) {
  if (check.state === "checking") return <CircularProgress size={18} />;
  if (check.state === "done") {
    return check.result.available ? (
      <CheckCircleOutlineIcon color="success" fontSize="small" aria-label="Available" />
    ) : (
      <ErrorOutlineIcon color="error" fontSize="small" aria-label="Not available" />
    );
  }
  return null;
}

function ProblemHint({ problems, touched }: { problems: string[]; touched: boolean }) {
  if (!touched || problems.length === 0) return null;
  return (
    <Typography variant="body2" color="text.secondary">
      {problems[0]}
    </Typography>
  );
}

function Summary({ request, countryName }: { request: SignupRequest; countryName?: string }) {
  const rows: [string, string][] = [
    ["Organisation", request.organization.name],
    ["Address", `${request.organization.slug}.modernlms`],
    ["Type", request.organization.kind],
    ["Size", request.organization.size_band],
    ["Country", countryName ?? request.organization.country_code],
    ["Time zone", request.organization.timezone],
    ["Contact phone", request.organization.contact_phone],
    [
      "Administrator",
      request.admin.use_fake_email
        ? `${request.admin.display_name} (a fake email will be made up)`
        : `${request.admin.display_name} <${request.admin.email}>`,
    ],
  ];
  return (
    <Box
      component="dl"
      sx={{
        display: "grid",
        gridTemplateColumns: { xs: "1fr", sm: "max-content 1fr" },
        columnGap: 3,
        rowGap: { xs: 0.25, sm: 1 },
        m: 0,
      }}
    >
      {rows.map(([label, value]) => (
        <Box key={label} sx={{ display: "contents" }}>
          <Typography component="dt" variant="body2" color="text.secondary" sx={{ mt: { xs: 1, sm: 0 } }}>
            {label}
          </Typography>
          <Typography component="dd" variant="body2" sx={{ m: 0, overflowWrap: "anywhere" }}>
            {value}
          </Typography>
        </Box>
      ))}
    </Box>
  );
}

function CheckYourEmail({ response, email }: { response: SignupResponse; email: string }) {
  const local = useClientValue(() => /(^|\.)localhost$/.test(window.location.hostname), false);
  const resendHref = `/signup/resend?slug=${encodeURIComponent(response.slug)}&email=${encodeURIComponent(email)}`;
  return (
    <GlassCard sx={{ p: { xs: 3, md: 4 } }}>
      <Stack spacing={2.5} alignItems="flex-start">
        <MarkEmailReadOutlinedIcon color="primary" sx={{ fontSize: 40 }} />
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Check your email
        </Typography>
        {response.fake_mailbox ? (
          <>
            <Typography color="text.secondary">
              Your fake inbox is ready. The confirmation link is waiting in it. You&apos;ll also sign
              in to your organisation with this address (and the password you chose).
            </Typography>
            <Box sx={{ width: "100%" }}>
              <FakeCredentials address={response.fake_mailbox.address} password={response.fake_mailbox.password} />
            </Box>
            <Button
              component={Link}
              href={`/fake-email-signin?address=${encodeURIComponent(response.fake_mailbox.address)}`}
              variant="contained"
            >
              Open fake inbox
            </Button>
          </>
        ) : null}
        <Typography color="text.secondary">
          We sent a confirmation link to <strong>{email}</strong>. Open it to create{" "}
          <strong>{response.slug}</strong>. The link expires in 24 hours, and the address is held
          for you until then.
        </Typography>
        {local && !response.fake_mailbox ? (
          <Alert severity="info" sx={{ width: "100%" }}>
            Running locally: the email is in Mailpit at{" "}
            <a href="http://localhost:8025" target="_blank" rel="noreferrer">
              localhost:8025
            </a>
            .
          </Alert>
        ) : null}
        <Typography variant="body2" color="text.secondary">
          No email? Check spam, or <Link href={resendHref}>send a new link</Link>.
        </Typography>
      </Stack>
    </GlassCard>
  );
}
