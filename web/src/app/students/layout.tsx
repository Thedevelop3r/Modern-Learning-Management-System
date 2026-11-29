import AppShell from "@/components/shell/AppShell";

export default function StudentsLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="students" title="Student portal">
      {children}
    </AppShell>
  );
}
