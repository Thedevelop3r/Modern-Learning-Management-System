import type { Metadata } from "next";
import AppShell from "@/components/shell/AppShell";

export const metadata: Metadata = {
  title: "Guardian portal",
};

export default function GuardianLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="guardian" title="Guardian portal">
      {children}
    </AppShell>
  );
}
