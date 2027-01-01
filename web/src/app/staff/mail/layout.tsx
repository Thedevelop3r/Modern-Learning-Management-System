import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Mail",
};

export default function StaffMailLayout({ children }: { children: React.ReactNode }) {
  return children;
}
