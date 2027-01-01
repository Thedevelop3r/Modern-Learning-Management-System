import type { Metadata } from "next";
import AppShell from "@/components/shell/AppShell";

export const metadata: Metadata = {
  title: "Provisioner console",
};

export default function ProvisionerLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="provisioner" title="Provisioner console">
      {children}
    </AppShell>
  );
}
