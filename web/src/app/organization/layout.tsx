import AppShell from "@/components/shell/AppShell";

export default function OrganizationLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="organization" title="Organization console">
      {children}
    </AppShell>
  );
}
