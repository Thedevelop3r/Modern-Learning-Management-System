"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import Divider from "@mui/material/Divider";
import FormControlLabel from "@mui/material/FormControlLabel";
import IconButton from "@mui/material/IconButton";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import Switch from "@mui/material/Switch";
import Tab from "@mui/material/Tab";
import Tabs from "@mui/material/Tabs";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import EditOutlinedIcon from "@mui/icons-material/EditOutlined";
import OpenInNewIcon from "@mui/icons-material/OpenInNew";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin, currentTenantSlug } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { listPrograms } from "@/lib/api/programs";
import {
  createFormField,
  createPortalAnnouncement,
  deleteFormField,
  deletePortalAnnouncement,
  getPortalSettings,
  listFormFields,
  listMailTemplates,
  listPortalAnnouncements,
  resetMailTemplate,
  saveMailTemplate,
  savePortalSettings,
  updateFormField,
  type FieldBody,
  type FieldType,
  type FormField,
  type MailTemplate,
  type PortalSettings,
} from "@/lib/api/portal";
import { useClientValue } from "@/lib/useClientValue";

const FIELD_TYPES: { value: FieldType; label: string }[] = [
  { value: "text", label: "Short answer" },
  { value: "textarea", label: "Paragraph" },
  { value: "number", label: "Number" },
  { value: "date", label: "Date" },
  { value: "select", label: "Choice" },
  { value: "checkbox", label: "Tick box" },
];

const TEMPLATE_NAMES: Record<string, string> = {
  application_received: "Application received",
  application_under_review: "Under review",
  entrance_test_scheduled: "Entrance test scheduled",
  application_rejected: "Not offered a place",
  application_accepted: "Accepted, with sign-in details",
  lms_welcome: "Welcome (to the new LMS mailbox)",
};

function useApi() {
  const { accessToken } = useAuth();
  return { origin: clientApiOrigin(), token: accessToken as string, ready: Boolean(accessToken) };
}

function errorText(err: unknown, fallback: string) {
  return err instanceof ApiError ? err.message : fallback;
}

export default function AdmissionPortalEditorPage() {
  const [tab, setTab] = useState(0);
  const slug = useClientValue(() => currentTenantSlug() ?? "", "");
  return (
    <Stack spacing={3}>
      <Stack direction={{ xs: "column", sm: "row" }} justifyContent="space-between" spacing={2}>
        <Box>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Admission portal
          </Typography>
          <Typography color="text.secondary">
            What applicants see, what the form asks, and the emails they get.
          </Typography>
        </Box>
        {slug ? (
          <Button href={`/apply?tenant=${encodeURIComponent(slug)}`} target="_blank" rel="noreferrer" endIcon={<OpenInNewIcon />}>
            View portal
          </Button>
        ) : null}
      </Stack>
      <Tabs value={tab} onChange={(_, v) => setTab(v)} variant="scrollable" allowScrollButtonsMobile>
        <Tab label="Settings & content" />
        <Tab label="Form questions" />
        <Tab label="Announcements" />
        <Tab label="Emails" />
      </Tabs>
      {tab === 0 ? <SettingsTab /> : tab === 1 ? <QuestionsTab /> : tab === 2 ? <AnnouncementsTab /> : <EmailsTab />}
    </Stack>
  );
}

// ---------------------------------------------------------------- settings

function SettingsTab() {
  const api = useApi();
  const settings = useQuery({
    queryKey: ["portal-settings", api.token],
    queryFn: () => getPortalSettings(api.origin, api.token),
    enabled: api.ready,
  });
  if (settings.isLoading) return <CircularProgress />;
  if (settings.isError || !settings.data) {
    return <Alert severity="error">{errorText(settings.error, "Couldn't load the portal settings.")}</Alert>;
  }
  return <SettingsForm initial={settings.data} />;
}

function SettingsForm({ initial }: { initial: PortalSettings }) {
  const api = useApi();
  const queryClient = useQueryClient();
  const { showToast } = useToast();
  const [form, setForm] = useState({
    is_open: initial.is_open,
    require_account: initial.require_account,
    headline: initial.headline ?? "",
    intro: initial.intro ?? "",
    requirements: initial.requirements ?? "",
    contact_email: initial.contact_email ?? "",
    contact_phone: initial.contact_phone ?? "",
    opens_on: initial.opens_on ?? "",
    closes_on: initial.closes_on ?? "",
  });
  const set = <K extends keyof typeof form>(key: K, value: (typeof form)[K]) => setForm((f) => ({ ...f, [key]: value }));
  const save = useMutation({
    mutationFn: () =>
      savePortalSettings(api.origin, api.token, {
        ...form,
        headline: form.headline || null,
        intro: form.intro || null,
        requirements: form.requirements || null,
        contact_email: form.contact_email || null,
        contact_phone: form.contact_phone || null,
        opens_on: form.opens_on || null,
        closes_on: form.closes_on || null,
      }),
    onSuccess: (saved) => {
      queryClient.setQueryData(["portal-settings", api.token], saved);
      showToast(saved.accepting_applications ? "Saved: the portal is accepting applications." : "Saved.", "success");
    },
    onError: (err) => showToast(errorText(err, "Couldn't save."), "error"),
  });

  return (
    <GlassCard sx={{ p: { xs: 2.5, md: 3.5 } }}>
      <Stack spacing={2.5}>
        <Stack direction="row" spacing={1.5} alignItems="center" flexWrap="wrap" useFlexGap>
          <FormControlLabel
            control={<Switch checked={form.is_open} onChange={(e) => set("is_open", e.target.checked)} />}
            label="Admissions open"
          />
          <Chip
            size="small"
            color={initial.accepting_applications ? "success" : "default"}
            label={initial.accepting_applications ? "Accepting applications now" : "Not accepting applications now"}
          />
        </Stack>
        <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
          <TextField
            type="date"
            label="Opens on"
            value={form.opens_on}
            onChange={(e) => set("opens_on", e.target.value)}
            fullWidth
            slotProps={{ inputLabel: { shrink: true } }}
            helperText="Optional"
          />
          <TextField
            type="date"
            label="Closes on"
            value={form.closes_on}
            onChange={(e) => set("closes_on", e.target.value)}
            fullWidth
            slotProps={{ inputLabel: { shrink: true } }}
            helperText="Optional; the last day applications are accepted"
          />
        </Stack>
        <TextField label="Headline" value={form.headline} onChange={(e) => set("headline", e.target.value)} fullWidth slotProps={{ htmlInput: { maxLength: 200 } }} />
        <TextField label="Introduction" value={form.intro} onChange={(e) => set("intro", e.target.value)} fullWidth multiline minRows={4} slotProps={{ htmlInput: { maxLength: 10000 } }} />
        <TextField label="Requirements" value={form.requirements} onChange={(e) => set("requirements", e.target.value)} fullWidth multiline minRows={3} slotProps={{ htmlInput: { maxLength: 10000 } }} />
        <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
          <TextField label="Admissions email" value={form.contact_email} onChange={(e) => set("contact_email", e.target.value)} fullWidth />
          <TextField label="Admissions phone" value={form.contact_phone} onChange={(e) => set("contact_phone", e.target.value)} fullWidth />
        </Stack>
        <Divider />
        <FormControlLabel
          control={<Checkbox checked={form.require_account} onChange={(e) => set("require_account", e.target.checked)} />}
          label="Require an applicant account (turns off the old anonymous application form)"
        />
        <Box>
          <Button variant="contained" onClick={() => save.mutate()} disabled={save.isPending}>
            {save.isPending ? "Saving…" : "Save"}
          </Button>
        </Box>
      </Stack>
    </GlassCard>
  );
}

// ---------------------------------------------------------------- questions

type FieldDraft = { id?: string; label: string; help_text: string; field_type: FieldType; options: string; required: boolean; program_id: string };
const EMPTY_FIELD: FieldDraft = { label: "", help_text: "", field_type: "text", options: "", required: false, program_id: "" };

function QuestionsTab() {
  const api = useApi();
  const queryClient = useQueryClient();
  const { showToast } = useToast();
  const [draft, setDraft] = useState<FieldDraft | null>(null);
  const fields = useQuery({
    queryKey: ["portal-fields", api.token],
    queryFn: () => listFormFields(api.origin, api.token),
    enabled: api.ready,
  });
  const programs = useQuery({
    queryKey: ["programs", api.token],
    queryFn: () => listPrograms(api.origin, api.token),
    enabled: api.ready,
  });
  const refresh = () => queryClient.invalidateQueries({ queryKey: ["portal-fields"] });
  const save = useMutation({
    mutationFn: (d: FieldDraft) => {
      const body: FieldBody = {
        label: d.label,
        help_text: d.help_text || null,
        field_type: d.field_type,
        options: d.field_type === "select" ? d.options.split("\n").map((o) => o.trim()).filter(Boolean) : null,
        required: d.required,
        program_id: d.program_id || null,
      };
      return d.id ? updateFormField(api.origin, api.token, d.id, body) : createFormField(api.origin, api.token, body);
    },
    onSuccess: () => {
      setDraft(null);
      showToast("Question saved.", "success");
      void refresh();
    },
    onError: (err) => showToast(errorText(err, "Couldn't save the question."), "error"),
  });
  const remove = useMutation({
    mutationFn: (id: string) => deleteFormField(api.origin, api.token, id),
    onSuccess: () => {
      showToast("Question removed.", "success");
      void refresh();
    },
    onError: (err) => showToast(errorText(err, "Couldn't remove the question."), "error"),
  });
  const programName = (id: string | null) =>
    id ? (programs.data?.find((p) => p.id === id)?.name ?? "One program") : "Every program";

  return (
    <GlassCard sx={{ p: { xs: 2.5, md: 3.5 } }}>
      <Stack spacing={2}>
        <Stack direction="row" justifyContent="space-between" alignItems="center">
          <Typography color="text.secondary" variant="body2">
            Asked on top of the fixed fields (name, date of birth, phone, guardian).
          </Typography>
          <Button startIcon={<AddOutlinedIcon />} variant="contained" onClick={() => setDraft(EMPTY_FIELD)}>
            Add question
          </Button>
        </Stack>
        {fields.isLoading ? (
          <CircularProgress />
        ) : (fields.data ?? []).length === 0 ? (
          <Typography color="text.secondary">No questions yet.</Typography>
        ) : (
          <Stack divider={<Divider flexItem />}>
            {(fields.data ?? []).map((field: FormField) => (
              <Stack key={field.id} direction="row" spacing={1.5} alignItems="center" sx={{ py: 1.25 }}>
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography sx={{ fontWeight: 600 }}>
                    {field.label}
                    {field.required ? " *" : ""}
                  </Typography>
                  <Typography variant="body2" color="text.secondary">
                    {FIELD_TYPES.find((t) => t.value === field.field_type)?.label} · {programName(field.program_id)}
                    {field.options ? ` · ${field.options.join(", ")}` : ""}
                  </Typography>
                </Box>
                <IconButton
                  aria-label="Edit"
                  onClick={() =>
                    setDraft({
                      id: field.id,
                      label: field.label,
                      help_text: field.help_text ?? "",
                      field_type: field.field_type,
                      options: (field.options ?? []).join("\n"),
                      required: field.required,
                      program_id: field.program_id ?? "",
                    })
                  }
                >
                  <EditOutlinedIcon />
                </IconButton>
                <IconButton
                  aria-label="Remove"
                  onClick={() => {
                    if (window.confirm(`Remove "${field.label}"? Answers already given keep it.`)) remove.mutate(field.id);
                  }}
                >
                  <DeleteOutlineIcon />
                </IconButton>
              </Stack>
            ))}
          </Stack>
        )}
      </Stack>

      {draft ? (
        <Dialog open onClose={() => setDraft(null)} fullWidth maxWidth="sm">
          <DialogTitle>{draft.id ? "Edit question" : "Add question"}</DialogTitle>
          <DialogContent>
            <Stack spacing={2} sx={{ pt: 1 }}>
              <TextField label="Question" value={draft.label} onChange={(e) => setDraft({ ...draft, label: e.target.value })} fullWidth autoFocus />
              <TextField label="Help text" value={draft.help_text} onChange={(e) => setDraft({ ...draft, help_text: e.target.value })} fullWidth />
              <TextField
                select
                label="Answer type"
                value={draft.field_type}
                onChange={(e) => setDraft({ ...draft, field_type: e.target.value as FieldType })}
                disabled={Boolean(draft.id)}
                helperText={draft.id ? "Fixed once created" : undefined}
                fullWidth
              >
                {FIELD_TYPES.map((t) => (
                  <MenuItem key={t.value} value={t.value}>
                    {t.label}
                  </MenuItem>
                ))}
              </TextField>
              {draft.field_type === "select" ? (
                <TextField
                  label="Choices (one per line)"
                  value={draft.options}
                  onChange={(e) => setDraft({ ...draft, options: e.target.value })}
                  fullWidth
                  multiline
                  minRows={3}
                />
              ) : null}
              <TextField
                select
                label="Asked for"
                value={draft.program_id}
                onChange={(e) => setDraft({ ...draft, program_id: e.target.value })}
                fullWidth
              >
                <MenuItem value="">Every program</MenuItem>
                {(programs.data ?? []).map((p) => (
                  <MenuItem key={p.id} value={p.id}>
                    {p.name}
                  </MenuItem>
                ))}
              </TextField>
              <FormControlLabel
                control={<Checkbox checked={draft.required} onChange={(e) => setDraft({ ...draft, required: e.target.checked })} />}
                label={draft.field_type === "checkbox" ? "Must be ticked" : "Required"}
              />
            </Stack>
          </DialogContent>
          <DialogActions>
            <Button onClick={() => setDraft(null)}>Cancel</Button>
            <Button variant="contained" onClick={() => save.mutate(draft)} disabled={save.isPending || !draft.label.trim()}>
              Save
            </Button>
          </DialogActions>
        </Dialog>
      ) : null}
    </GlassCard>
  );
}

// ---------------------------------------------------------------- announcements

function AnnouncementsTab() {
  const api = useApi();
  const queryClient = useQueryClient();
  const { showToast } = useToast();
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const announcements = useQuery({
    queryKey: ["portal-announcements", api.token],
    queryFn: () => listPortalAnnouncements(api.origin, api.token),
    enabled: api.ready,
  });
  const refresh = () => queryClient.invalidateQueries({ queryKey: ["portal-announcements"] });
  const post = useMutation({
    mutationFn: () => createPortalAnnouncement(api.origin, api.token, { title, body }),
    onSuccess: () => {
      setTitle("");
      setBody("");
      showToast("Posted on the portal.", "success");
      void refresh();
    },
    onError: (err) => showToast(errorText(err, "Couldn't post."), "error"),
  });
  const remove = useMutation({
    mutationFn: (id: string) => deletePortalAnnouncement(api.origin, api.token, id),
    onSuccess: () => void refresh(),
    onError: (err) => showToast(errorText(err, "Couldn't remove."), "error"),
  });
  return (
    <Stack spacing={3}>
      <GlassCard sx={{ p: { xs: 2.5, md: 3.5 } }}>
        <Stack spacing={2}>
          <Typography sx={{ fontWeight: 600 }}>New announcement</Typography>
          <TextField label="Title" value={title} onChange={(e) => setTitle(e.target.value)} fullWidth slotProps={{ htmlInput: { maxLength: 200 } }} />
          <TextField label="Message" value={body} onChange={(e) => setBody(e.target.value)} fullWidth multiline minRows={3} />
          <Box>
            <Button variant="contained" onClick={() => post.mutate()} disabled={post.isPending || !title.trim() || !body.trim()}>
              Post on portal
            </Button>
          </Box>
        </Stack>
      </GlassCard>
      <GlassCard sx={{ p: { xs: 2.5, md: 3.5 } }}>
        {(announcements.data ?? []).length === 0 ? (
          <Typography color="text.secondary">Nothing posted yet.</Typography>
        ) : (
          <Stack divider={<Divider flexItem />} spacing={1.5}>
            {(announcements.data ?? []).map((a) => (
              <Stack key={a.id} direction="row" spacing={1.5} alignItems="flex-start">
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography sx={{ fontWeight: 600 }}>{a.title}</Typography>
                  <Typography variant="caption" color="text.secondary">
                    {new Date(a.created_at).toLocaleString()}
                  </Typography>
                  <Typography variant="body2" sx={{ whiteSpace: "pre-wrap", mt: 0.5 }}>
                    {a.body}
                  </Typography>
                </Box>
                <IconButton
                  aria-label="Remove"
                  onClick={() => {
                    if (window.confirm("Take this announcement off the portal?")) remove.mutate(a.id);
                  }}
                >
                  <DeleteOutlineIcon />
                </IconButton>
              </Stack>
            ))}
          </Stack>
        )}
      </GlassCard>
    </Stack>
  );
}

// ---------------------------------------------------------------- emails

function EmailsTab() {
  const api = useApi();
  const templates = useQuery({
    queryKey: ["mail-templates", api.token],
    queryFn: () => listMailTemplates(api.origin, api.token),
    enabled: api.ready,
  });
  if (templates.isLoading) return <CircularProgress />;
  if (!templates.data) return <Alert severity="error">{errorText(templates.error, "Couldn't load the emails.")}</Alert>;
  return (
    <Stack spacing={2}>
      <Alert severity="info">
        Placeholders: {templates.data.placeholders.map((p) => `{{${p}}}`).join(", ")}. They&apos;re filled
        in when each email is sent.
      </Alert>
      {templates.data.templates.map((t) => (
        <TemplateEditor key={t.kind} template={t} />
      ))}
    </Stack>
  );
}

function TemplateEditor({ template }: { template: MailTemplate }) {
  const api = useApi();
  const queryClient = useQueryClient();
  const { showToast } = useToast();
  const [subject, setSubject] = useState(template.subject);
  const [body, setBody] = useState(template.body);
  const dirty = subject !== template.subject || body !== template.body;
  const onSaved = (saved: MailTemplate, message: string) => {
    setSubject(saved.subject);
    setBody(saved.body);
    showToast(message, "success");
    void queryClient.invalidateQueries({ queryKey: ["mail-templates"] });
  };
  const save = useMutation({
    mutationFn: () => saveMailTemplate(api.origin, api.token, template.kind, { subject, body }),
    onSuccess: (saved) => onSaved(saved, "Email saved."),
    onError: (err) => showToast(errorText(err, "Couldn't save the email."), "error"),
  });
  const reset = useMutation({
    mutationFn: () => resetMailTemplate(api.origin, api.token, template.kind),
    onSuccess: (saved) => onSaved(saved, "Back to the built-in wording."),
    onError: (err) => showToast(errorText(err, "Couldn't reset the email."), "error"),
  });
  return (
    <GlassCard sx={{ p: { xs: 2.5, md: 3 } }}>
      <Stack spacing={2}>
        <Stack direction="row" spacing={1} alignItems="center">
          <Typography sx={{ fontWeight: 600, flex: 1 }}>{TEMPLATE_NAMES[template.kind] ?? template.kind}</Typography>
          {template.customised ? <Chip size="small" label="Customised" color="primary" /> : <Chip size="small" label="Built-in" />}
        </Stack>
        <TextField label="Subject" value={subject} onChange={(e) => setSubject(e.target.value)} fullWidth slotProps={{ htmlInput: { maxLength: 200 } }} />
        <TextField label="Message" value={body} onChange={(e) => setBody(e.target.value)} fullWidth multiline minRows={5} />
        <Stack direction="row" spacing={1}>
          <Button variant="contained" size="small" onClick={() => save.mutate()} disabled={!dirty || save.isPending}>
            Save
          </Button>
          <Button size="small" onClick={() => reset.mutate()} disabled={!template.customised || reset.isPending}>
            Use built-in wording
          </Button>
        </Stack>
      </Stack>
    </GlassCard>
  );
}
