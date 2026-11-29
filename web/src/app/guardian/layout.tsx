import AppShell from "@/components/shell/AppShell";

export default function GuardianLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="guardian" title="Guardian portal">
      {children}
    </AppShell>
  );
}
