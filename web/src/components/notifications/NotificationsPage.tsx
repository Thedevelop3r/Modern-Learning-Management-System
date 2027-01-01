"use client";

import { useEffect, useState } from "react";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Switch from "@mui/material/Switch";
import FormControlLabel from "@mui/material/FormControlLabel";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import Chip from "@mui/material/Chip";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  listNotificationPreferences,
  listNotificationsPage,
  markNotificationRead,
  setNotificationPreference,
} from "@/lib/api/notifications";
import { ApiError } from "@/lib/api/http";
import {
  disableBrowserPush,
  enableBrowserPush,
  getBrowserPushState,
  type BrowserPushState,
} from "@/lib/push/registerPush";

function kindLabel(kind: string): string {
  return kind
    .split("_")
    .map((w) => w[0]?.toUpperCase() + w.slice(1))
    .join(" ");
}

export default function NotificationsPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [pushState, setPushState] = useState<BrowserPushState>("unconfigured");
  const [pushBusy, setPushBusy] = useState(false);

  useEffect(() => {
    setPushState(getBrowserPushState());
  }, []);

  async function handleBrowserPushToggle(checked: boolean) {
    if (!accessToken) return;
    setPushBusy(true);
    try {
      const next = checked
        ? await enableBrowserPush(clientApiOrigin(), accessToken)
        : await disableBrowserPush(clientApiOrigin(), accessToken);
      setPushState(next);
      if (next === "enabled") {
        showToast("Browser push notifications enabled.", "success");
      } else if (next === "blocked") {
        showToast("Notifications are blocked in your browser settings.", "error");
      } else {
        showToast("Browser push notifications turned off.", "info");
      }
    } catch (error) {
      showToast(
        error instanceof ApiError || error instanceof Error
          ? error.message
          : "Could not update browser push settings.",
        "error",
      );
    } finally {
      setPushBusy(false);
    }
  }

  const notificationsQuery = useInfiniteQuery({
    queryKey: ["notifications", accessToken],
    queryFn: ({ pageParam }) =>
      listNotificationsPage(clientApiOrigin(), accessToken as string, {
        limit: 50,
        before: pageParam,
      }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (lastPage) => lastPage.nextCursor ?? undefined,
    enabled: !!accessToken,
  });

  const notifications = notificationsQuery.data?.pages.flatMap((page) => page.items) ?? [];

  const preferencesQuery = useQuery({
    queryKey: ["notification-preferences", accessToken],
    queryFn: () => listNotificationPreferences(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const readMutation = useMutation({
    mutationFn: (id: string) => markNotificationRead(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["notifications"] }),
  });

  const preferenceMutation = useMutation({
    mutationFn: ({ kind, email, push }: { kind: string; email: boolean; push: boolean }) =>
      setNotificationPreference(clientApiOrigin(), accessToken as string, kind, { email, push }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["notification-preferences"] }),
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save this preference.", "error");
    },
  });

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Notifications
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Recent notifications, and which ones you get by email or push.
        </Typography>
      </Stack>

      {pushState !== "unconfigured" && pushState !== "unsupported" ? (
        <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
          <Stack direction="row" alignItems="center" justifyContent="space-between" spacing={2}>
            <Stack>
              <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                Browser notifications
              </Typography>
              <Typography variant="body2" color="text.secondary">
                {pushState === "blocked"
                  ? "Blocked in your browser settings. Allow notifications for this site to enable them."
                  : pushState === "enabled"
                    ? "Enabled on this browser — you will receive alerts even when this tab is closed."
                    : "Turn on to receive alerts on this browser while the tab is closed."}
              </Typography>
            </Stack>
            <FormControlLabel
              control={
                <Switch
                  checked={pushState === "enabled"}
                  disabled={pushBusy || pushState === "blocked" || !accessToken}
                  onChange={(_, checked) => handleBrowserPushToggle(checked)}
                />
              }
              label={
                pushState === "blocked"
                  ? "Blocked"
                  : pushState === "enabled"
                    ? "On"
                    : "Off"
              }
            />
          </Stack>
        </GlassCard>
      ) : null}

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Recent
        </Typography>
        <Stack spacing={1}>
          {notificationsQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Loading…
            </Typography>
          ) : null}
          {notifications.length === 0 && !notificationsQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Nothing yet.
            </Typography>
          ) : null}
          {notifications.map((n) => (
            <Stack key={n.id} direction="row" alignItems="center" justifyContent="space-between">
              <Stack>
                <Stack direction="row" spacing={1} alignItems="center">
                  <Typography variant="body2" sx={{ fontWeight: n.read ? 400 : 700 }}>
                    {n.title}
                  </Typography>
                  {!n.read ? <Chip size="small" color="primary" label="New" /> : null}
                </Stack>
                <Typography variant="caption" color="text.secondary">
                  {n.body}
                </Typography>
              </Stack>
              {!n.read ? (
                <Button size="small" onClick={() => readMutation.mutate(n.id)}>
                  Mark read
                </Button>
              ) : null}
            </Stack>
          ))}
          {notificationsQuery.hasNextPage ? (
            <Button
              size="small"
              variant="outlined"
              disabled={notificationsQuery.isFetchingNextPage}
              onClick={() => notificationsQuery.fetchNextPage()}
              sx={{ alignSelf: "flex-start", mt: 1 }}
            >
              {notificationsQuery.isFetchingNextPage ? "Loading older…" : "Load older"}
            </Button>
          ) : null}
        </Stack>
      </GlassCard>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Preferences
        </Typography>
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell>Kind</TableCell>
              <TableCell align="center">Email</TableCell>
              <TableCell align="center">Push</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {(preferencesQuery.data ?? []).map((pref) => (
              <TableRow key={pref.kind}>
                <TableCell>{kindLabel(pref.kind)}</TableCell>
                <TableCell align="center">
                  <FormControlLabel
                    control={
                      <Switch
                        size="small"
                        checked={pref.email}
                        onChange={(e) =>
                          preferenceMutation.mutate({ kind: pref.kind, email: e.target.checked, push: pref.push })
                        }
                      />
                    }
                    label=""
                  />
                </TableCell>
                <TableCell align="center">
                  <FormControlLabel
                    control={
                      <Switch
                        size="small"
                        checked={pref.push}
                        onChange={(e) =>
                          preferenceMutation.mutate({ kind: pref.kind, email: pref.email, push: e.target.checked })
                        }
                      />
                    }
                    label=""
                  />
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </GlassCard>
    </Stack>
  );
}
