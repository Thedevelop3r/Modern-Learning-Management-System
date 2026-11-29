import Alert from "@mui/material/Alert";

/** Shown on every fake-inbox page, so nobody mistakes it for real email. */
export default function FakeMailBanner() {
  return (
    <Alert severity="warning" variant="outlined" sx={{ mb: 3 }}>
      <strong>Development fake inbox — not real email.</strong> Messages sent to fake addresses are
      kept on this platform and never leave it. Use it while trying the platform out, never for
      anything that matters.
    </Alert>
  );
}
