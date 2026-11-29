"use client";

import { useCallback, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import CircularProgress from "@mui/material/CircularProgress";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import MailClient from "./MailClient";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { lmsMailAdapter, myMailboxes } from "@/lib/api/lmsMail";

/**
 * Mail in every console (`/students/mail`, `/staff/mail`,
 * `/organization/mail`, `/guardian/mail`): the member's own LMS mailbox
 * (created the first time they open it) and any shared ones they may use.
 */
export default function LmsMailPage() {
  const { accessToken } = useAuth();
  const queryClient = useQueryClient();
  const [chosen, setChosen] = useState<string | null>(null);
  const mailboxes = useQuery({
    queryKey: ["lms-mailboxes", accessToken],
    queryFn: () => myMailboxes(clientApiOrigin(), accessToken as string),
    enabled: Boolean(accessToken),
    refetchInterval: 30_000,
  });
  const list = mailboxes.data ?? [];
  const current = list.find((m) => m.id === chosen) ?? list[0];
  const adapter = useMemo(
    () => (current && accessToken ? lmsMailAdapter(clientApiOrigin(), accessToken, current) : null),
    // The adapter only depends on which mailbox and whose token.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [current?.id, accessToken],
  );
  const onChanged = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ["lms-mailboxes"] });
  }, [queryClient]);

  if (mailboxes.isLoading || !accessToken) {
    return (
      <Box sx={{ textAlign: "center", py: 8 }}>
        <CircularProgress />
      </Box>
    );
  }
  if (mailboxes.isError || !current || !adapter) {
    return (
      <Alert severity="error">
        {mailboxes.error instanceof ApiError ? mailboxes.error.message : "Couldn't open your mailbox."}
      </Alert>
    );
  }

  return (
    <Stack spacing={2.5}>
      <Stack direction={{ xs: "column", sm: "row" }} spacing={2} justifyContent="space-between" alignItems={{ sm: "center" }}>
        <Box sx={{ minWidth: 0 }}>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Mail
          </Typography>
          <Typography color="text.secondary" sx={{ overflowWrap: "anywhere" }}>
            {current.address}
          </Typography>
        </Box>
        {list.length > 1 ? (
          <TextField
            select
            size="small"
            label="Mailbox"
            value={current.id}
            onChange={(e) => setChosen(e.target.value)}
            sx={{ minWidth: 260 }}
          >
            {list.map((m) => (
              <MenuItem key={m.id} value={m.id}>
                {m.kind === "shared" ? `${m.display_name} (shared)` : "My mailbox"}
                {m.unread ? ` · ${m.unread} unread` : ""}
              </MenuItem>
            ))}
          </TextField>
        ) : null}
      </Stack>
      <MailClient key={current.id} adapter={adapter} unread={current.unread} onChanged={onChanged} />
    </Stack>
  );
}
