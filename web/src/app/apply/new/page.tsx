"use client";

import { useState } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import CircularProgress from "@mui/material/CircularProgress";
import Divider from "@mui/material/Divider";
import FormControlLabel from "@mui/material/FormControlLabel";
import FormHelperText from "@mui/material/FormHelperText";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import PortalShell from "@/components/portal/PortalShell";
import { ApiError } from "@/lib/api/http";
import { fieldsForProgram, missingAnswers, type FormField, type PublicPortal } from "@/lib/api/portal";
import { applicantMe, submitApplication } from "@/lib/applicantClient";

/** The application form. `middleware.ts` requires an applicant session. */
export default function NewApplicationPage() {
  return (
    <PortalShell maxWidth="md" action={<Button component={Link} href="/apply/dashboard" size="small">My applications</Button>}>
      {(portal) => <ApplicationForm portal={portal} />}
    </PortalShell>
  );
}

function ApplicationForm({ portal }: { portal: PublicPortal }) {
  const router = useRouter();
  const queryClient = useQueryClient();
  const me = useQuery({ queryKey: ["applicant-me"], queryFn: applicantMe, retry: false });
  const [programId, setProgramId] = useState("");
  const [names, setNames] = useState<{ first: string | null; last: string | null }>({ first: null, last: null });
  const [dob, setDob] = useState("");
  const [phone, setPhone] = useState("");
  const [guardian, setGuardian] = useState({ name: "", email: "", phone: "" });
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Prefill the name from the account until it's edited.
  const [defaultFirst, ...rest] = (me.data?.display_name ?? "").split(" ");
  const firstName = names.first ?? defaultFirst ?? "";
  const lastName = names.last ?? rest.join(" ");

  const fields = programId ? fieldsForProgram(portal.form_fields, programId) : [];
  const missing = missingAnswers(fields, answers);
  const ready = programId !== "" && firstName.trim() !== "" && lastName.trim() !== "" && missing.length === 0;

  async function submit() {
    setError(null);
    setBusy(true);
    try {
      await submitApplication({
        program_id: programId,
        first_name: firstName.trim(),
        last_name: lastName.trim(),
        date_of_birth: dob || null,
        phone: phone.trim() || null,
        guardian_name: guardian.name.trim() || null,
        guardian_email: guardian.email.trim() || null,
        guardian_phone: guardian.phone.trim() || null,
        answers: fields
          .filter((f) => (answers[f.id] ?? "").trim() !== "")
          .map((f) => ({ field_id: f.id, value: answers[f.id] })),
      });
      await queryClient.invalidateQueries({ queryKey: ["my-applications"] });
      router.push("/apply/dashboard");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't send your application. Try again in a moment.");
      setBusy(false);
    }
  }

  if (!portal.accepting_applications) {
    return <Alert severity="info">Admissions aren&apos;t open right now.</Alert>;
  }

  return (
    <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
      <Box
        component="form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) void submit();
        }}
      >
        <Stack spacing={3}>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Apply to {portal.organization_name}
          </Typography>

          <TextField
            select
            label="Program"
            value={programId}
            onChange={(e) => setProgramId(e.target.value)}
            fullWidth
            required
          >
            {portal.programs.map((p) => (
              <MenuItem key={p.id} value={p.id}>
                {p.name} ({p.code})
              </MenuItem>
            ))}
          </TextField>

          <Section title="About you">
            <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
              <TextField label="First name" value={firstName} onChange={(e) => setNames((n) => ({ ...n, first: e.target.value }))} fullWidth required />
              <TextField label="Last name" value={lastName} onChange={(e) => setNames((n) => ({ ...n, last: e.target.value }))} fullWidth required />
            </Stack>
            <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
              <TextField
                label="Date of birth"
                type="date"
                value={dob}
                onChange={(e) => setDob(e.target.value)}
                fullWidth
                slotProps={{ inputLabel: { shrink: true } }}
              />
              <TextField label="Phone" value={phone} onChange={(e) => setPhone(e.target.value)} fullWidth autoComplete="tel" />
            </Stack>
          </Section>

          <Section title="Parent or guardian" hint="Needed for applicants under 18.">
            <TextField label="Name" value={guardian.name} onChange={(e) => setGuardian((g) => ({ ...g, name: e.target.value }))} fullWidth />
            <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
              <TextField label="Email" value={guardian.email} onChange={(e) => setGuardian((g) => ({ ...g, email: e.target.value }))} fullWidth />
              <TextField label="Phone" value={guardian.phone} onChange={(e) => setGuardian((g) => ({ ...g, phone: e.target.value }))} fullWidth />
            </Stack>
          </Section>

          {fields.length > 0 ? (
            <Section title="Questions">
              {fields.map((field) => (
                <Question
                  key={field.id}
                  field={field}
                  value={answers[field.id] ?? ""}
                  onChange={(value) => setAnswers((a) => ({ ...a, [field.id]: value }))}
                />
              ))}
            </Section>
          ) : null}

          {programId && missing.length > 0 ? (
            <Typography variant="body2" color="text.secondary">
              Still needed: {missing.join(", ")}
            </Typography>
          ) : null}
          {error ? <Alert severity="error">{error}</Alert> : null}
          <Stack direction="row" spacing={1.5} justifyContent="flex-end">
            <Button component={Link} href="/apply/dashboard" disabled={busy}>
              Cancel
            </Button>
            <Button type="submit" variant="contained" size="large" disabled={busy || !ready}>
              {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Submit application"}
            </Button>
          </Stack>
        </Stack>
      </Box>
    </GlassCard>
  );
}

function Section({ title, hint, children }: { title: string; hint?: string; children: React.ReactNode }) {
  return (
    <Stack spacing={2}>
      <Divider />
      <Box>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          {title}
        </Typography>
        {hint ? (
          <Typography variant="body2" color="text.secondary">
            {hint}
          </Typography>
        ) : null}
      </Box>
      {children}
    </Stack>
  );
}

function Question({ field, value, onChange }: { field: FormField; value: string; onChange: (value: string) => void }) {
  const label = field.label;
  const help = field.help_text ?? undefined;
  switch (field.field_type) {
    case "checkbox":
      return (
        <Box>
          <FormControlLabel
            control={<Checkbox checked={value === "true"} onChange={(e) => onChange(e.target.checked ? "true" : "")} />}
            label={`${label}${field.required ? " *" : ""}`}
          />
          {help ? <FormHelperText sx={{ ml: 4 }}>{help}</FormHelperText> : null}
        </Box>
      );
    case "select":
      return (
        <TextField select label={label} value={value} onChange={(e) => onChange(e.target.value)} required={field.required} helperText={help} fullWidth>
          <MenuItem value="">
            <em>Choose…</em>
          </MenuItem>
          {(field.options ?? []).map((o) => (
            <MenuItem key={o} value={o}>
              {o}
            </MenuItem>
          ))}
        </TextField>
      );
    case "date":
      return (
        <TextField
          type="date"
          label={label}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          required={field.required}
          helperText={help}
          fullWidth
          slotProps={{ inputLabel: { shrink: true } }}
        />
      );
    default:
      return (
        <TextField
          label={label}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          required={field.required}
          helperText={help}
          fullWidth
          type={field.field_type === "number" ? "number" : "text"}
          multiline={field.field_type === "textarea"}
          minRows={field.field_type === "textarea" ? 4 : undefined}
          slotProps={{ htmlInput: { maxLength: field.field_type === "textarea" ? 5000 : 500 } }}
        />
      );
  }
}
