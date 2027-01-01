import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Calendar",
};

export default function GuardianCalendarLayout({ children }: { children: React.ReactNode }) {
  return children;
}
