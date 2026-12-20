import type { Metadata } from "next";
import AppShell from "@/components/shell/AppShell";

export const metadata: Metadata = {
  title: "Staff portal",
};

export default function StaffLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="staff" title="Staff portal">
      {children}
    </AppShell>
  );
}
