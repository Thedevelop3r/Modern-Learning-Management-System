import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Messages",
};

export default function StaffMessagesLayout({ children }: { children: React.ReactNode }) {
  return children;
}
