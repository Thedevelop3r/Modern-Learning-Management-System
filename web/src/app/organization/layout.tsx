import type { Metadata } from "next";
import AppShell from "@/components/shell/AppShell";

export const metadata: Metadata = {
  title: "Organization console",
};

export default function OrganizationLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="organization" title="Organization console">
      {children}
    </AppShell>
  );
}
