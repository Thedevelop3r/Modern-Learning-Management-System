import AppShell from "@/components/shell/AppShell";

export default function StaffLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="staff" title="Staff portal">
      {children}
    </AppShell>
  );
}
