import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Application Dashboard",
};

export default function ApplyDashboardLayout({ children }: { children: React.ReactNode }) {
  return children;
}
