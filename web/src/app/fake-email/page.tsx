"use client";

import { useCallback, useEffect, useMemo } from "react";
import { useRouter } from "next/navigation";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import LogoutIcon from "@mui/icons-material/Logout";
import PublicShell from "@/components/public/PublicShell";
import FakeMailBanner from "@/components/mail/FakeMailBanner";
import MailClient from "@/components/mail/MailClient";
import { ApiError } from "@/lib/api/http";
import { fakeInboxMe, fakeMailAdapter, signOutOfInbox } from "@/lib/fakeMailClient";

/** The signed-in development fake inbox. `middleware.ts` sends anyone without a session to `/fake-email-signin`. */
export default function FakeEmailPage() {
  const router = useRouter();
  const queryClient = useQueryClient();
  const me = useQuery({
    queryKey: ["fake-mail-me"],
    queryFn: fakeInboxMe,
    refetchInterval: 15_000,
    retry: false,
  });
  const address = me.data?.address;
  const adapter = useMemo(() => (address ? fakeMailAdapter(address) : null), [address]);
  const onChanged = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ["fake-mail-me"] });
  }, [queryClient]);

  async function signOut() {
    await signOutOfInbox().catch(() => undefined);
    queryClient.clear();
    router.push("/fake-email-signin");
  }

  // An expired session: back to sign-in (the proxy has cleared the cookie).
  const expired = me.error instanceof ApiError && me.error.status === 401;
  useEffect(() => {
    if (expired) router.replace("/fake-email-signin");
  }, [expired, router]);
  if (expired) return null;

  return (
    <PublicShell
      maxWidth="lg"
      action={
        me.data ? (
          <Stack direction="row" spacing={1.5} alignItems="center" sx={{ minWidth: 0 }}>
            <Box sx={{ minWidth: 0, textAlign: "right", display: { xs: "none", sm: "block" } }}>
              <Typography variant="body2" sx={{ fontWeight: 600 }} noWrap>
                {me.data.display_name}
              </Typography>
              <Typography variant="caption" color="text.secondary" noWrap component="div">
                {me.data.address}
              </Typography>
            </Box>
            <Button size="small" startIcon={<LogoutIcon />} onClick={() => void signOut()}>
              Sign out
            </Button>
          </Stack>
        ) : null
      }
    >
      <FakeMailBanner />
      {me.isLoading ? (
        <Box sx={{ textAlign: "center", mt: 8 }}>
          <CircularProgress />
        </Box>
      ) : me.isError || !adapter ? (
        <Alert severity="error">Couldn&apos;t open this inbox. Try signing in again.</Alert>
      ) : (
        <>
          <Typography
            variant="body2"
            color="text.secondary"
            sx={{ mb: 2, display: { xs: "block", sm: "none" }, overflowWrap: "anywhere" }}
          >
            {me.data?.address}
          </Typography>
          <MailClient adapter={adapter} unread={me.data?.unread} onChanged={onChanged} />
        </>
      )}
    </PublicShell>
  );
}
