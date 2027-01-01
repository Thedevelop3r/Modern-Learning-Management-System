import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Calendar",
};

export default function StaffCalendarLayout({ children }: { children: React.ReactNode }) {
  return children;
}
