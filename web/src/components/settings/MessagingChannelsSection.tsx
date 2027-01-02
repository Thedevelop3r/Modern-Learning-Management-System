"use client";

import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Button from "@mui/material/Button";
import Divider from "@mui/material/Divider";
import FormControlLabel from "@mui/material/FormControlLabel";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import Switch from "@mui/material/Switch";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import SendOutlinedIcon from "@mui/icons-material/SendOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  getMessagingChannels,
  testMessagingChannel,
  updateMessagingChannels,
} from "@/lib/api/messagingChannels";

export default function MessagingChannelsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [smsEnabled, setSmsEnabled] = useState(false);
  const [twilioSid, setTwilioSid] = useState("");
  const [twilioToken, setTwilioToken] = useState("");
  const [twilioFrom, setTwilioFrom] = useState("");
  const [waEnabled, setWaEnabled] = useState(false);
  const [waPhoneId, setWaPhoneId] = useState("");
  const [waToken, setWaToken] = useState("");

  const [testChannel, setTestChannel] = useState<"sms" | "whatsapp">("sms");
  const [testPhone, setTestPhone] = useState("");

  const query = useQuery({
    queryKey: ["messaging-channels", accessToken],
    queryFn: () => getMessagingChannels(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  useEffect(() => {
    if (!query.data) return;
    setSmsEnabled(query.data.sms_enabled);
    setTwilioSid(query.data.twilio_account_sid ?? "");
    setTwilioFrom(query.data.twilio_from_number ?? "");
    setWaEnabled(query.data.whatsapp_enabled);
    setWaPhoneId(query.data.whatsapp_phone_number_id ?? "");
  }, [query.data]);

  const saveMutation = useMutation({
    mutationFn: () =>
      updateMessagingChannels(clientApiOrigin(), accessToken as string, {
        sms_enabled: smsEnabled,
        twilio_account_sid: twilioSid || undefined,
        twilio_auth_token: twilioToken || undefined,
        twilio_from_number: twilioFrom || undefined,
        whatsapp_enabled: waEnabled,
        whatsapp_phone_number_id: waPhoneId || undefined,
        whatsapp_access_token: waToken || undefined,
      }),
    onSuccess: () => {
      showToast("SMS and WhatsApp channel settings saved.", "success");
      setTwilioToken("");
      setWaToken("");
      queryClient.invalidateQueries({ queryKey: ["messaging-channels"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not save channel settings.", "error");
    },
  });

  const testMutation = useMutation({
    mutationFn: () =>
      testMessagingChannel(clientApiOrigin(), accessToken as string, {
        channel: testChannel,
        to: testPhone.trim(),
      }),
    onSuccess: (res) => {
      showToast(`Test ${res.channel.toUpperCase()} sent to ${res.to}.`, "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not send test message.", "error");
    },
  });

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2.5}>
        <Stack>
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            SMS & WhatsApp notifications
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Configure Twilio SMS and Meta WhatsApp Cloud API credentials for attendance alerts,
            admissions updates, and overdue fee reminders.
          </Typography>
        </Stack>

        <Stack spacing={1.5}>
          <FormControlLabel
            control={<Switch checked={smsEnabled} onChange={(e) => setSmsEnabled(e.target.checked)} />}
            label="Enable SMS notifications (Twilio)"
          />
          <Stack direction={{ xs: "column", md: "row" }} spacing={1.5}>
            <TextField
              label="Twilio Account SID"
              size="small"
              fullWidth
              value={twilioSid}
              onChange={(e) => setTwilioSid(e.target.value)}
            />
            <TextField
              label="Twilio Auth Token"
              type="password"
              size="small"
              fullWidth
              value={twilioToken}
              onChange={(e) => setTwilioToken(e.target.value)}
              placeholder={
                query.data?.has_twilio_auth_token
                  ? "Leave blank to keep stored token"
                  : "Enter auth token"
              }
            />
            <TextField
              label="From number"
              size="small"
              fullWidth
              placeholder="+15551234567"
              value={twilioFrom}
              onChange={(e) => setTwilioFrom(e.target.value)}
            />
          </Stack>
        </Stack>

        <Divider />

        <Stack spacing={1.5}>
          <FormControlLabel
            control={<Switch checked={waEnabled} onChange={(e) => setWaEnabled(e.target.checked)} />}
            label="Enable WhatsApp notifications (Meta Cloud API)"
          />
          <Stack direction={{ xs: "column", md: "row" }} spacing={1.5}>
            <TextField
              label="WhatsApp Phone Number ID"
              size="small"
              fullWidth
              value={waPhoneId}
              onChange={(e) => setWaPhoneId(e.target.value)}
            />
            <TextField
              label="Permanent Access Token"
              type="password"
              size="small"
              fullWidth
              value={waToken}
              onChange={(e) => setWaToken(e.target.value)}
              placeholder={
                query.data?.has_whatsapp_access_token
                  ? "Leave blank to keep stored token"
                  : "Enter access token"
              }
            />
          </Stack>
        </Stack>

        <Stack direction="row" justifyContent="flex-end">
          <Button
            variant="contained"
            disabled={saveMutation.isPending}
            onClick={() => saveMutation.mutate()}
          >
            Save messaging channels
          </Button>
        </Stack>

        <Divider />

        <Stack direction={{ xs: "column", sm: "row" }} spacing={1.5} alignItems={{ sm: "center" }}>
          <TextField
            select
            label="Channel"
            size="small"
            sx={{ minWidth: 140 }}
            value={testChannel}
            onChange={(e) => setTestChannel(e.target.value as "sms" | "whatsapp")}
          >
            <MenuItem value="sms">SMS</MenuItem>
            <MenuItem value="whatsapp">WhatsApp</MenuItem>
          </TextField>
          <TextField
            label="Recipient phone (E.164)"
            size="small"
            placeholder="+923001234567"
            fullWidth
            value={testPhone}
            onChange={(e) => setTestPhone(e.target.value)}
          />
          <Button
            variant="outlined"
            startIcon={<SendOutlinedIcon />}
            disabled={!testPhone.trim() || testMutation.isPending}
            onClick={() => testMutation.mutate()}
            sx={{ flexShrink: 0 }}
          >
            Send test
          </Button>
        </Stack>
      </Stack>
    </GlassCard>
  );
}
