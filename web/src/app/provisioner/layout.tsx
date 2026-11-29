import AppShell from "@/components/shell/AppShell";

export default function ProvisionerLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="provisioner" title="Provisioner console">
      {children}
    </AppShell>
  );
}
