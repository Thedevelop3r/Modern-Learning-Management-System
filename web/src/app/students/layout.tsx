import type { Metadata } from "next";
import AppShell from "@/components/shell/AppShell";

export const metadata: Metadata = {
  title: "Student portal",
};

export default function StudentsLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="students" title="Student portal">
      {children}
    </AppShell>
  );
}
