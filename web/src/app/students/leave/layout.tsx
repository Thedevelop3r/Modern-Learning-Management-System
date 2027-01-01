import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Leave Requests",
};

export default function StudentLeaveLayout({ children }: { children: React.ReactNode }) {
  return children;
}
